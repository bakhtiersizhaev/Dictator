//! Audio recording module using cpal
//! 
//! Records microphone input at 16kHz mono and outputs WAV bytes.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, Stream, SupportedStreamConfig};
use log::{debug, error, info, warn};
use std::sync::{Arc, Mutex};

/// Audio recorder for capturing microphone input
pub struct AudioRecorder {
    stream: Option<Stream>,
    buffer: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
    selected_device_name: Option<String>,
}

impl AudioRecorder {
    /// Create a new audio recorder with default preferences
    pub fn new() -> Self {
        info!("[AUDIO] Creating new AudioRecorder");
        Self {
            stream: None,
            buffer: Arc::new(Mutex::new(Vec::new())),
            sample_rate: 16000,
            // Default to Shure MV7 if available, will fallback to system default
            selected_device_name: Some("Microphone (6- Shure MV7)".to_string()),
        }
    }

    /// List available input devices
    pub fn list_devices() -> Result<Vec<String>, String> {
        let host = cpal::default_host();
        let devices = host.input_devices().map_err(|e| e.to_string())?;
        
        let mut names = Vec::new();
        for device in devices {
            if let Ok(name) = device.name() {
                names.push(name);
            }
        }
        Ok(names)
    }

    /// Set a specific input device by name
    pub fn set_device(&mut self, device_name: Option<String>) {
        info!("[AUDIO] Setting recording device to: {:?}", device_name);
        self.selected_device_name = device_name;
    }

    /// Start recording from the selected or default input device
    pub fn start(&mut self) -> Result<(), String> {
        info!("[AUDIO] Starting recording...");
        
        let host = cpal::default_host();
        info!("[AUDIO] Using host: {:?}", host.id());
        
        // Find selected device or use default
        let device = if let Some(ref name) = self.selected_device_name {
            info!("[AUDIO] Looking for device: {}", name);
            host.input_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.name().map(|n| n == *name).unwrap_or(false))
                .ok_or_else(|| {
                    warn!("[AUDIO] Selected device not found, falling back to default");
                    "Selected device not found".to_string() 
                })
                .or_else(|_| host.default_input_device().ok_or("No default device".to_string()))?
        } else {
            host.default_input_device()
                .ok_or_else(|| {
                    error!("[AUDIO] No input device available!");
                    "No input device available".to_string()
                })?
        };

        info!("[AUDIO] Using input device: {:?}", device.name().unwrap_or_default());

        let config = self.get_config(&device)?;
        self.sample_rate = config.sample_rate().0;
        info!("[AUDIO] Config: {} Hz, {} channels, format: {:?}", 
            config.sample_rate().0, 
            config.channels(),
            config.sample_format()
        );

        // Clear any previous recording
        if let Ok(mut buffer) = self.buffer.lock() {
            buffer.clear();
            debug!("[AUDIO] Buffer cleared");
        }

        let buffer_clone = Arc::clone(&self.buffer);
        let channels = config.channels() as usize;

        let stream = match config.sample_format() {
            SampleFormat::F32 => self.build_stream::<f32>(&device, &config.into(), buffer_clone, channels),
            SampleFormat::I16 => self.build_stream::<i16>(&device, &config.into(), buffer_clone, channels),
            SampleFormat::U16 => self.build_stream::<u16>(&device, &config.into(), buffer_clone, channels),
            format => {
                error!("[AUDIO] Unsupported sample format: {:?}", format);
                return Err(format!("Unsupported sample format: {:?}", format));
            }
        }?;

        stream.play().map_err(|e| {
            error!("[AUDIO] Failed to start stream: {}", e);
            format!("Failed to start stream: {}", e)
        })?;
        
        self.stream = Some(stream);
        info!("[AUDIO] ✅ Recording started successfully!");

        Ok(())
    }

    /// Stop recording and return WAV bytes
    pub fn stop(&mut self) -> Result<Vec<u8>, String> {
        info!("[AUDIO] Stopping recording...");
        
        // Drop stream to stop recording
        self.stream = None;
        debug!("[AUDIO] Stream dropped");

        let samples = {
            let buffer = self.buffer.lock()
                .map_err(|e| {
                    error!("[AUDIO] Failed to lock buffer: {}", e);
                    format!("Failed to lock buffer: {}", e)
                })?;
            buffer.clone()
        };

        info!("[AUDIO] Recorded {} samples ({:.2} seconds at {} Hz)", 
            samples.len(), 
            samples.len() as f64 / self.sample_rate as f64,
            self.sample_rate
        );

        if samples.is_empty() {
            warn!("[AUDIO] No audio recorded!");
            return Err("No audio recorded".to_string());
        }

        // Convert to WAV
        let wav_bytes = samples_to_wav(&samples, self.sample_rate);
        info!("[AUDIO] ✅ Generated WAV: {} bytes", wav_bytes.len());
        
        // Clear buffer for next recording
        if let Ok(mut buffer) = self.buffer.lock() {
            buffer.clear();
        }

        Ok(wav_bytes)
    }

    /// Check if currently recording
    #[allow(dead_code)]
    pub fn is_recording(&self) -> bool {
        self.stream.is_some()
    }

    fn get_config(&self, device: &cpal::Device) -> Result<SupportedStreamConfig, String> {
        debug!("[AUDIO] Getting supported configs...");
        
        let supported_configs = device
            .supported_input_configs()
            .map_err(|e| {
                error!("[AUDIO] Failed to get supported configs: {}", e);
                format!("Failed to get supported configs: {}", e)
            })?;

        let configs: Vec<_> = supported_configs.collect();
        debug!("[AUDIO] Found {} supported configs", configs.len());
        
        for (i, c) in configs.iter().enumerate() {
            debug!("[AUDIO]   Config {}: {} channels, {}-{} Hz, {:?}", 
                i, c.channels(), c.min_sample_rate().0, c.max_sample_rate().0, c.sample_format());
        }

        // Prefer 16kHz mono, but accept what's available
        let config = configs.into_iter()
            .filter(|c| c.channels() == 1 || c.channels() == 2)
            .min_by(|a, b| {
                // Priority 1: Sample Format (I16 > F32 > others)
                let score = |fmt: SampleFormat| match fmt {
                    SampleFormat::I16 => 0,  // Prefer I16 for smaller payload
                    SampleFormat::F32 => 1,
                    SampleFormat::U16 => 2,
                    _ => 3, 
                };
                
                let score_a = score(a.sample_format());
                let score_b = score(b.sample_format());
                
                if score_a != score_b {
                    return score_a.cmp(&score_b);
                }

                // Priority 2: Sample Rate (closer to 16000 is better)
                let diff_a = (a.min_sample_rate().0 as i32 - 16000).abs();
                let diff_b = (b.min_sample_rate().0 as i32 - 16000).abs();
                
                diff_a.cmp(&diff_b)
            })
            .ok_or_else(|| {
                error!("[AUDIO] No suitable input config found");
                "No suitable input config found".to_string()
            })?;

        // Use minimum sample rate that's >= 16000, or the max available
        let sample_rate = if config.min_sample_rate().0 <= 16000 && config.max_sample_rate().0 >= 16000 {
            cpal::SampleRate(16000)
        } else {
            config.min_sample_rate()
        };

        Ok(config.with_sample_rate(sample_rate))
    }

    fn build_stream<T>(
        &self,
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        buffer: Arc<Mutex<Vec<f32>>>,
        channels: usize,
    ) -> Result<Stream, String>
    where
        T: Sample + cpal::SizedSample,
        f32: cpal::FromSample<T>,
    {
        debug!("[AUDIO] Building input stream with {} channels", channels);
        
        let err_fn = |err| error!("[AUDIO] Stream error: {}", err);

        let stream = device
            .build_input_stream(
                config,
                move |data: &[T], _: &cpal::InputCallbackInfo| {
                    if let Ok(mut buf) = buffer.lock() {
                        // Convert to mono f32 samples
                        for chunk in data.chunks(channels) {
                            let sample: f32 = chunk
                                .iter()
                                .map(|s| f32::from_sample(*s))
                                .sum::<f32>() / channels as f32;
                            buf.push(sample);
                        }
                    }
                },
                err_fn,
                None, // No timeout
            )
            .map_err(|e| {
                error!("[AUDIO] Failed to build stream: {}", e);
                format!("Failed to build stream: {}", e)
            })?;

        debug!("[AUDIO] Input stream built successfully");
        Ok(stream)
    }
}

impl Default for AudioRecorder {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert f32 samples to WAV format bytes
fn samples_to_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let num_samples = samples.len();
    let byte_rate = sample_rate * 2; // 16-bit mono = 2 bytes per sample
    let data_size = (num_samples * 2) as u32;
    let file_size = 36 + data_size;

    let mut wav = Vec::with_capacity(44 + num_samples * 2);

    // RIFF header
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&file_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");

    // fmt chunk
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // Chunk size
    wav.extend_from_slice(&1u16.to_le_bytes());  // Audio format (PCM)
    wav.extend_from_slice(&1u16.to_le_bytes());  // Num channels (mono)
    wav.extend_from_slice(&sample_rate.to_le_bytes()); // Sample rate
    wav.extend_from_slice(&byte_rate.to_le_bytes()); // Byte rate
    wav.extend_from_slice(&2u16.to_le_bytes());  // Block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample

    // data chunk
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());

    // Convert f32 samples to i16 and append
    for sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let i16_sample = (clamped * 32767.0) as i16;
        wav.extend_from_slice(&i16_sample.to_le_bytes());
    }

    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wav_header() {
        let samples = vec![0.0f32; 100];
        let wav = samples_to_wav(&samples, 16000);
        
        // Check RIFF header
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        
        // Check data chunk
        assert_eq!(&wav[36..40], b"data");
    }

    #[test]
    fn test_recorder_creation() {
        let recorder = AudioRecorder::new();
        assert!(!recorder.is_recording());
    }
}
