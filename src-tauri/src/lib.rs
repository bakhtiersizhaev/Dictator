//! Dictator - Voice-to-text with Gemini API
//! 
//! Hotkey triggers recording → Audio sent to Gemini → Clean text returned → Clipboard

mod audio;
mod gemini;
mod hotkey;

use audio::AudioRecorder;
use gemini::GeminiClient;
use hotkey::{get_available_triggers, HotkeyEvent, HotkeyManager, TriggerConfig};

use log::{debug, error, info, warn};
use std::sync::{Arc, Mutex, RwLock};
use std::{thread, time};
use tauri::{AppHandle, Emitter, Manager, State};

/// Application state shared across commands
pub struct AppState {
    api_key: Mutex<Option<String>>,
    model: Mutex<String>,
    custom_prompt: Mutex<String>,
    /// Shared trigger config - updated from UI, read by HotkeyManager
    trigger_config: Arc<RwLock<TriggerConfig>>,
    recorder: Mutex<AudioRecorder>,
    is_recording: Mutex<bool>,
}

const DEFAULT_PROMPT: &str = r#"Ты профессиональный редактор голосовых заметок.

ЗАДАЧА: Очистить транскрипцию, сохранив естественную речь.

ЯЗЫКИ:
- Основной: русский
- Поддержка: английский, испанский
- Определяй язык автоматически и транскрибируй на нём
- НЕ переводи — пиши на том языке, который слышишь

ПРАВИЛА ОЧИСТКИ:
- Убери слова-паразиты (RU: ну, типа, короче, как бы, в общем, эээ, ммм; EN: um, uh, like, you know; ES: pues, este, o sea)
- Исправь самокоррекции: оставь только финальную версию
- Убери повторы слов и заикания
- Добавь базовую пунктуацию (точки, запятые, вопросы)

СОХРАНЯЙ КАК ЕСТЬ:
- Бренды: Google, YouTube, Gemini, Telegram, Apple, ChatGPT, OpenAI, Anthropic, Claude
- IT-термины: API, frontend, backend, screenshot, thumbnail, pipeline, deploy
- Названия моделей: GPT-4, Claude, Gemini, Llama
- Англицизмы в русской речи если уместны

ФОРМАТИРОВАНИЕ:
- Разделяй логические блоки пустой строкой
- Пиши связным текстом

НЕ ДЕЛАЙ:
- Не добавляй слова от себя
- Не пересказывай и не сокращай
- Не меняй смысл
- Не переводи между языками
- Не флуди знаками: избегай лишних тире (—, –, -), многоточий (...), восклицательных знаков

Выводи только очищенный текст без пояснений."#;

impl Default for AppState {
    fn default() -> Self {
        Self {
            api_key: Mutex::new(None),
            model: Mutex::new("gemini-2.5-flash-lite".to_string()),
            custom_prompt: Mutex::new(DEFAULT_PROMPT.to_string()),
            trigger_config: Arc::new(RwLock::new(TriggerConfig::default())),
            recorder: Mutex::new(AudioRecorder::new()),
            is_recording: Mutex::new(false),
        }
    }
}

/// Set the Gemini API key
#[tauri::command]
fn set_api_key(api_key: String, state: State<AppState>) -> Result<(), String> {
    info!("[LIB] Setting API key (length: {} chars)", api_key.len());
    let mut key = state.api_key.lock().map_err(|e| e.to_string())?;
    *key = Some(api_key);
    info!("[LIB] ✅ API key saved");
    Ok(())
}

/// Get current API key status (not the key itself for security)
#[tauri::command]
fn has_api_key(state: State<AppState>) -> bool {
    let has = state.api_key.lock().map(|k| k.is_some()).unwrap_or(false);
    debug!("[LIB] has_api_key: {}", has);
    has
}

/// Set the Gemini model to use
#[tauri::command]
fn set_model(model: String, state: State<AppState>) -> Result<(), String> {
    info!("[LIB] Setting model to: {}", model);
    let mut m = state.model.lock().map_err(|e| e.to_string())?;
    *m = model;
    Ok(())
}

/// Get the current model
#[tauri::command]
fn get_model(state: State<AppState>) -> String {
    state.model.lock().map(|m| m.clone()).unwrap_or_else(|_| "gemini-2.0-flash".to_string())
}

/// Get list of available Gemini models
/// Get list of available Gemini models (async fetch)
#[tauri::command]
async fn list_models(state: State<'_, AppState>) -> Result<Vec<(String, String)>, String> {
    info!("[LIB] Fetching models list from API...");
    
    let api_key = {
        let guard = state.api_key.lock().map_err(|e| e.to_string())?;
        match &*guard {
            Some(k) => k.clone(),
            None => {
                warn!("[LIB] No API key set, returning fallback list");
                return Ok(vec![
                    ("gemini-2.0-flash".to_string(), "Default".to_string()),
                    ("gemini-1.5-flash".to_string(), "Gemini 1.5 Flash".to_string()),
                ]);
            }
        }
    };

    gemini::fetch_models(&api_key).await
}

/// Get list of available trigger options
#[tauri::command]
fn list_triggers() -> Vec<(String, String)> {
    info!("[LIB] Listing available triggers");
    get_available_triggers()
        .into_iter()
        .map(|(config, name)| {
            let json = serde_json::to_string(&config).unwrap_or_default();
            (json, name)
        })
        .collect()
}

/// Set the trigger key/button
#[tauri::command]
fn set_trigger(trigger_json: String, state: State<AppState>) -> Result<(), String> {
    info!("[LIB] Setting trigger: {}", trigger_json);
    
    let config: TriggerConfig = serde_json::from_str(&trigger_json)
        .map_err(|e| format!("Invalid trigger config: {}", e))?;
    
    // Update shared trigger config - HotkeyManager reads this via Arc
    {
        let mut t = state.trigger_config.write().map_err(|e| e.to_string())?;
        *t = config;
    }
    
    info!("[LIB] ✅ Trigger updated");
    Ok(())
}

/// Get current trigger config
#[tauri::command]
fn get_trigger(state: State<AppState>) -> String {
    state.trigger_config.read()
        .map(|t| serde_json::to_string(&*t).unwrap_or_default())
        .unwrap_or_default()
}

/// Get current system prompt
#[tauri::command]
fn get_prompt(state: State<AppState>) -> String {
    state.custom_prompt.lock()
        .map(|p| p.clone())
        .unwrap_or_else(|_| DEFAULT_PROMPT.to_string())
}

/// Set custom system prompt
#[tauri::command]
fn set_prompt(prompt: String, state: State<AppState>) -> Result<(), String> {
    info!("[LIB] Setting custom prompt ({} chars)", prompt.len());
    let mut p = state.custom_prompt.lock().map_err(|e| e.to_string())?;
    *p = prompt;
    Ok(())
}

/// Reset prompt to default
#[tauri::command]
fn reset_prompt(state: State<AppState>) -> Result<String, String> {
    info!("[LIB] Resetting prompt to default");
    let mut p = state.custom_prompt.lock().map_err(|e| e.to_string())?;
    *p = DEFAULT_PROMPT.to_string();
    Ok(DEFAULT_PROMPT.to_string())
}

// ============================================================================
// Portable Storage - Save/Load config next to EXE
// ============================================================================

use std::fs;
use std::path::PathBuf;

/// Get the directory where the EXE is located (for portable mode)
fn get_app_dir() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map_err(|e| format!("Failed to get exe path: {}", e))?
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "Failed to get exe directory".to_string())
}

/// Save config to JSON file next to EXE
#[tauri::command]
fn save_config(config_json: String) -> Result<(), String> {
    let app_dir = get_app_dir()?;
    let config_path = app_dir.join("config.json");
    
    info!("[LIB] Saving config to {:?}", config_path);
    
    fs::write(&config_path, &config_json)
        .map_err(|e| format!("Failed to save config: {}", e))?;
    
    info!("[LIB] ✅ Config saved ({} bytes)", config_json.len());
    Ok(())
}

/// Load config from JSON file next to EXE
#[tauri::command]
fn load_config() -> Result<String, String> {
    let app_dir = get_app_dir()?;
    let config_path = app_dir.join("config.json");
    
    info!("[LIB] Loading config from {:?}", config_path);
    
    if !config_path.exists() {
        info!("[LIB] Config file not found, returning empty");
        return Ok("{}".to_string());
    }
    
    let content = fs::read_to_string(&config_path)
        .map_err(|e| format!("Failed to read config: {}", e))?;
    
    info!("[LIB] ✅ Config loaded ({} bytes)", content.len());
    Ok(content)
}

/// List available audio input devices
#[tauri::command]
fn list_audio_devices() -> Result<Vec<String>, String> {
    info!("[LIB] Listing audio devices");
    AudioRecorder::list_devices()
}

/// Set audio input device (None = default)
#[tauri::command]
fn set_audio_device(device_name: Option<String>, state: State<AppState>) -> Result<(), String> {
    info!("[LIB] Setting audio device command: {:?}", device_name);
    let mut recorder = state.recorder.lock().map_err(|e| e.to_string())?;
    recorder.set_device(device_name);
    Ok(())
}

/// Start audio recording
#[tauri::command]
fn start_recording(state: State<AppState>) -> Result<(), String> {
    info!("[LIB] ▶️ start_recording called");
    
    let mut recorder = state.recorder.lock().map_err(|e| {
        error!("[LIB] Failed to lock recorder: {}", e);
        e.to_string()
    })?;
    
    let mut is_recording = state.is_recording.lock().map_err(|e| {
        error!("[LIB] Failed to lock is_recording: {}", e);
        e.to_string()
    })?;
    
    if *is_recording {
        warn!("[LIB] Already recording, ignoring start_recording");
        return Err("Already recording".to_string());
    }
    
    recorder.start()?;
    *is_recording = true;
    
    info!("[LIB] ✅ Recording started");
    Ok(())
}

/// Stop recording and transcribe with Gemini
#[tauri::command]
async fn stop_recording(state: State<'_, AppState>) -> Result<String, String> {
    info!("[LIB] ⏹️ stop_recording called");
    
    // Get audio data
    let audio_bytes = {
        let mut recorder = state.recorder.lock().map_err(|e| {
            error!("[LIB] Failed to lock recorder: {}", e);
            e.to_string()
        })?;
        
        let mut is_recording = state.is_recording.lock().map_err(|e| {
            error!("[LIB] Failed to lock is_recording: {}", e);
            e.to_string()
        })?;
        
        if !*is_recording {
            warn!("[LIB] Not recording, ignoring stop_recording");
            return Err("Not recording".to_string());
        }
        
        *is_recording = false;
        recorder.stop()?
    };

    info!("[LIB] Got {} bytes of audio", audio_bytes.len());

    // Get API key, model, and custom prompt
    let (api_key, model, prompt) = {
        let key = state.api_key.lock().map_err(|e| e.to_string())?;
        let model = state.model.lock().map_err(|e| e.to_string())?;
        let prompt = state.custom_prompt.lock().map_err(|e| e.to_string())?;
        (
            key.clone().ok_or_else(|| {
                error!("[LIB] API key not set!");
                "API key not set".to_string()
            })?,
            model.clone(),
            prompt.clone()
        )
    };

    info!("[LIB] Sending to Gemini (model: {})...", model);

    // Fallback models that support audio INPUT (not TTS/output models)
    // Note: tts, native-audio-dialog, and gemma models don't support audio input
    let fallback_models = vec![
        model.clone(),  // Try primary model first
        "gemini-2.5-flash-lite".to_string(),
        "gemini-2.5-flash".to_string(),
        "gemini-1.5-flash".to_string(),
        "gemini-2.0-flash".to_string(),
        "gemini-1.5-pro".to_string(),
    ];
    
    let mut last_error = String::new();
    let mut transcript: Option<String> = None;
    
    for try_model in fallback_models {
        // Skip if this is the same as primary and we already tried it
        if try_model != model || transcript.is_none() && last_error.is_empty() {
            info!("[LIB] Trying model: {}", try_model);
            
            let client = GeminiClient::with_model(api_key.clone(), try_model.clone());
            match client.transcribe_audio(&audio_bytes, &prompt).await {
                Ok(result) => {
                    if try_model != model {
                        info!("[LIB] ✅ Fallback to {} succeeded!", try_model);
                    }
                    transcript = Some(result);
                    break;
                }
                Err(e) => {
                    let is_quota_error = e.contains("429") || e.contains("RESOURCE_EXHAUSTED") || e.contains("quota");
                    let is_audio_not_supported = e.contains("Audio input modality is not enabled") || e.contains("INVALID_ARGUMENT");
                    
                    if is_quota_error {
                        warn!("[LIB] ⚠️ Model {} quota exceeded, trying fallback...", try_model);
                        last_error = e;
                        continue;
                    } else if is_audio_not_supported {
                        warn!("[LIB] ⚠️ Model {} doesn't support audio input, trying fallback...", try_model);
                        last_error = e;
                        continue;
                    } else {
                        // Non-retryable error
                        return Err(e);
                    }
                }
            }
        }
    }
    
    let transcript = transcript.ok_or_else(|| {
        error!("[LIB] ❌ All models failed with quota errors");
        format!("All models quota exceeded. Last error: {}", last_error)
    })?;

    // Safe UTF-8 truncation for logging
    let log_preview: String = transcript.chars().take(50).collect();
    let truncated = transcript.chars().count() > 50;
    info!("[LIB] Got transcript: \"{}{}\"", log_preview, if truncated { "..." } else { "" });

    // Copy to clipboard
    match copy_to_clipboard(&transcript) {
        Ok(_) => {
            info!("[LIB] ✅ Copied to clipboard");
            // Trigger auto-paste
            thread::spawn(|| {
                paste_from_clipboard();
            });
        },
        Err(e) => warn!("[LIB] Failed to copy to clipboard: {}", e),
    }

    Ok(transcript)
}

/// Check if currently recording
#[tauri::command]
fn is_recording(state: State<AppState>) -> bool {
    let recording = state.is_recording.lock().map(|r| *r).unwrap_or(false);
    debug!("[LIB] is_recording: {}", recording);
    recording
}

/// Copy text to system clipboard using Windows native API
#[cfg(windows)]
fn copy_to_clipboard(text: &str) -> Result<(), String> {
    use clipboard_win::{formats, set_clipboard};
    
    debug!("[LIB] Copying {} chars to clipboard (Windows API)", text.len());
    
    set_clipboard(formats::Unicode, text)
        .map_err(|e| format!("Clipboard error: {}", e))?;
    
    info!("[LIB] ✅ Text copied to clipboard successfully");
    Ok(())
}

#[cfg(not(windows))]
fn copy_to_clipboard(text: &str) -> Result<(), String> {
    debug!("[LIB] Copying {} chars to clipboard", text.len());
    let mut clipboard = Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text).map_err(|e| e.to_string())?;
    Ok(())
}

/// Simulate Ctrl+V to paste from clipboard using Windows SendInput API
#[cfg(windows)]
fn paste_from_clipboard() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, 
        KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_CONTROL, VK_V,
    };
    
    info!("[LIB] ⌨️ Simulating Ctrl+V (Windows SendInput)...");
    
    // Give OS time to update clipboard
    thread::sleep(time::Duration::from_millis(50));
    
    unsafe {
        let inputs: [INPUT; 4] = [
            // Ctrl down
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_CONTROL,
                        wScan: 0,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            // V down
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_V,
                        wScan: 0,
                        dwFlags: KEYBD_EVENT_FLAGS(0),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            // V up
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_V,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            // Ctrl up
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_CONTROL,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        
        let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        if sent == 4 {
            info!("[LIB] ✅ Ctrl+V simulated via SendInput");
        } else {
            error!("[LIB] SendInput returned {}, expected 4", sent);
        }
    }
}

#[cfg(not(windows))]
fn paste_from_clipboard() {
    info!("[LIB] ⌨️ Simulating Ctrl+V...");
    
    thread::sleep(time::Duration::from_millis(100));

    if let Err(e) = simulate(&EventType::KeyPress(Key::ControlLeft)) {
        error!("[LIB] Failed to press Ctrl: {:?}", e);
        return;
    }
    thread::sleep(time::Duration::from_millis(20));

    if let Err(e) = simulate(&EventType::KeyPress(Key::KeyV)) {
        error!("[LIB] Failed to press V: {:?}", e);
    }
    thread::sleep(time::Duration::from_millis(20));

    if let Err(e) = simulate(&EventType::KeyRelease(Key::KeyV)) {
        error!("[LIB] Failed to release V: {:?}", e);
    }
    thread::sleep(time::Duration::from_millis(20));

    if let Err(e) = simulate(&EventType::KeyRelease(Key::ControlLeft)) {
        error!("[LIB] Failed to release Ctrl: {:?}", e);
    }
    
    info!("[LIB] ✅ Ctrl+V simulated");
}

/// Start the hotkey listener in background
fn start_hotkey_listener(app: AppHandle, state: &AppState) {
    info!("[LIB] Starting hotkey listener in background thread");

    // Clone the shared trigger config Arc - HotkeyManager will read updates from it
    let trigger_config = Arc::clone(&state.trigger_config);
    
    // Create HotkeyManager with shared trigger config
    let manager = HotkeyManager::with_shared_trigger(trigger_config);
    info!("[LIB] ✅ HotkeyManager created with shared trigger config");

    std::thread::spawn(move || {
        loop {
            if let Some(event) = manager.recv() {
                match event {
                    HotkeyEvent::Pressed => {
                        info!("[LIB] 📢 Emitting hotkey-pressed event to frontend");
                        if let Err(e) = app.emit("hotkey-pressed", ()) {
                            error!("[LIB] Failed to emit hotkey-pressed: {}", e);
                        }
                    }
                    HotkeyEvent::Released => {
                        info!("[LIB] 📢 Emitting hotkey-released event to frontend");
                        if let Err(e) = app.emit("hotkey-released", ()) {
                            error!("[LIB] Failed to emit hotkey-released: {}", e);
                        }
                    }
                }
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Initialize logger - will output to terminal
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("debug"))
        .format_timestamp_millis()
        .init();
    
    info!("===========================================");
    info!("  Dictator starting...");
    info!("===========================================");
    
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            set_api_key,
            has_api_key,
            set_model,
            get_model,
            list_models,
            set_trigger,
            get_trigger,
            list_triggers,
            get_prompt,
            set_prompt,
            reset_prompt,
            save_config,
            load_config,
            list_audio_devices,
            set_audio_device,
            start_recording,
            stop_recording,
            is_recording,
        ])
        .setup(|app| {
            info!("[SETUP] Tauri app setup...");
            
            // Start hotkey listener
            let state = app.state::<AppState>();
            start_hotkey_listener(app.handle().clone(), state.inner());
            
            info!("[SETUP] ✅ Setup complete");
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
