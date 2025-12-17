//! Gemini API client for audio transcription
//! 
//! Sends audio to Gemini 2.0 Flash API and receives transcribed + cleaned text.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use log::{debug, error, info, warn};
use reqwest::Client;
use serde::{Deserialize, Serialize};
// Removed unused serde_json::json import, assuming manual struct usage or add if needed later. But I see I will need it for logic? No, fetch_models uses structs.
// Wait, I used json! macro in previous attempt? No.

const GEMINI_API_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";

#[derive(Debug, Deserialize)]
pub struct ModelListResponse {
    models: Option<Vec<ModelInfo>>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ModelInfo {
    name: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    #[serde(rename = "supportedGenerationMethods")]
    supported_methods: Option<Vec<String>>,
}

/// Fetch available models from API
pub async fn fetch_models(api_key: &str) -> Result<Vec<(String, String)>, String> {
    let client = Client::new();
    let url = format!("{}?key={}", GEMINI_API_URL, api_key);

    debug!("[GEMINI] Fetching models from {}", url);

    let resp = client.get(&url)
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("API Error: {}", resp.status()));
    }

    let list: ModelListResponse = resp.json()
        .await
        .map_err(|e| format!("Parse error: {}", e))?;

    let mut models = Vec::new();

    if let Some(api_models) = list.models {
        for m in api_models {
            // Filter only models that support content generation
            if let Some(methods) = &m.supported_methods {
                if methods.iter().any(|method| method == "generateContent") {
                    let id = m.name.replace("models/", "");
                    let name = m.display_name.unwrap_or_else(|| id.clone());
                    // Filter out embedding-only models or weird ones if needed.
                    // For now, keep everything that supports generateContent
                    if !id.contains("embedding") && !id.contains("aqa") {
                         models.push((id, name));
                    }
                }
            }
        }
    }

    // Sort: putting Gemini 2.0 and 1.5 at the top
    models.sort_by(|a, b| {
        // Simple heuristic: newer versions (higher numbers) first
        b.0.cmp(&a.0)
    });

    Ok(models)
}

/// Gemini API client
pub struct GeminiClient {
    client: Client,
    api_key: String,
    model: String,
}

#[derive(Serialize)]
struct GeminiRequest {
    #[serde(rename = "systemInstruction", skip_serializing_if = "Option::is_none")]
    system_instruction: Option<SystemInstruction>,
    contents: Vec<Content>,
    #[serde(rename = "generationConfig", skip_serializing_if = "Option::is_none")]
    generation_config: Option<GenerationConfig>,
}

#[derive(Serialize)]
struct SystemInstruction {
    parts: Vec<TextPart>,
}

#[derive(Serialize)]
struct TextPart {
    text: String,
}

#[derive(Serialize)]
struct GenerationConfig {
    temperature: f32,
    #[serde(rename = "maxOutputTokens")]
    max_output_tokens: u32,
}

#[derive(Serialize)]
struct Content {
    role: String,
    parts: Vec<Part>,
}

#[derive(Serialize)]
#[serde(untagged)]
#[allow(dead_code)]
enum Part {
    Text { text: String },
    InlineData { 
        #[serde(rename = "inlineData")]
        inline_data: InlineData 
    },
}

#[derive(Serialize)]
struct InlineData {
    #[serde(rename = "mimeType")]
    mime_type: String,
    data: String,
}

#[derive(Deserialize, Debug)]
struct GeminiResponse {
    candidates: Option<Vec<Candidate>>,
    error: Option<GeminiError>,
}

#[derive(Deserialize, Debug)]
struct Candidate {
    content: CandidateContent,
}

#[derive(Deserialize, Debug)]
struct CandidateContent {
    parts: Vec<ResponsePart>,
}

#[derive(Deserialize, Debug)]
struct ResponsePart {
    text: Option<String>,
}

#[derive(Deserialize, Debug)]
struct GeminiError {
    message: String,
    code: Option<i32>,
    status: Option<String>,
}

impl GeminiClient {
    /// Create new Gemini client with API key
    #[allow(dead_code)]
    pub fn new(api_key: String) -> Self {
        Self::with_model(api_key, "gemini-2.0-flash".to_string())
    }

    /// Create client with custom model
    pub fn with_model(api_key: String, model: String) -> Self {
        info!("[GEMINI] Creating client with model: {}", model);
        Self {
            client: Client::new(),
            api_key,
            model,
        }
    }



    /// Transcribe audio and clean up the text
    /// 
    /// Takes WAV audio bytes and custom prompt, sends to Gemini API, returns cleaned transcript.
    pub async fn transcribe_audio(&self, audio_bytes: &[u8], prompt: &str) -> Result<String, String> {
        info!("[GEMINI] Starting transcription...");
        info!("[GEMINI] Audio size: {} bytes ({:.2} KB)", audio_bytes.len(), audio_bytes.len() as f64 / 1024.0);
        info!("[GEMINI] Model: {}", self.model);
        info!("[GEMINI] Prompt length: {} chars", prompt.len());
        
        let audio_base64 = BASE64.encode(audio_bytes);
        debug!("[GEMINI] Base64 encoded size: {} chars", audio_base64.len());
        
        let request = GeminiRequest {
            // System instruction contains the cleanup/editing prompt
            system_instruction: Some(SystemInstruction {
                parts: vec![TextPart { text: prompt.to_string() }],
            }),
            // Contents has user role with audio data only
            // System instruction already tells the model what to do
            contents: vec![Content {
                role: "user".to_string(),
                parts: vec![
                    Part::InlineData {
                        inline_data: InlineData {
                            mime_type: "audio/wav".to_string(),
                            data: audio_base64,
                        },
                    },
                ],
            }],
            // Low temperature for consistent, deterministic output
            generation_config: Some(GenerationConfig {
                temperature: 0.1,
                max_output_tokens: 8192,
            }),
        };

        let url = format!(
            "{}/{}:generateContent?key={}",
            GEMINI_API_URL, self.model, self.api_key
        );
        
        // Don't log the full URL with API key!
        info!("[GEMINI] Sending request to {}/{}:generateContent", GEMINI_API_URL, self.model);

        let response = self.client
            .post(&url)
            .json(&request)
            .send()
            .await
            .map_err(|e| {
                error!("[GEMINI] ❌ HTTP request failed: {}", e);
                format!("HTTP request failed: {}", e)
            })?;

        let status = response.status();
        info!("[GEMINI] Response status: {}", status);
        
        let body = response.text().await
            .map_err(|e| {
                error!("[GEMINI] Failed to read response body: {}", e);
                format!("Failed to read response: {}", e)
            })?;

        debug!("[GEMINI] Response body length: {} chars", body.len());

        if !status.is_success() {
            error!("[GEMINI] ❌ API error ({}): {}", status, body);
            return Err(format!("API error ({}): {}", status, body));
        }

        let gemini_response: GeminiResponse = serde_json::from_str(&body)
            .map_err(|e| {
                error!("[GEMINI] Failed to parse response: {} - Body: {}", e, &body[..body.len().min(500)]);
                format!("Failed to parse response: {}", e)
            })?;

        debug!("[GEMINI] Parsed response: {:?}", gemini_response);

        if let Some(error) = gemini_response.error {
            error!("[GEMINI] ❌ API returned error: {} (code: {:?}, status: {:?})", 
                error.message, error.code, error.status);
            return Err(format!("Gemini error: {}", error.message));
        }

        let text = gemini_response
            .candidates
            .and_then(|c| c.into_iter().next())
            .and_then(|c| c.content.parts.into_iter().next())
            .and_then(|p| p.text)
            .ok_or_else(|| {
                warn!("[GEMINI] No text in response");
                "No text in response".to_string()
            })?;

        let result = text.trim().to_string();
        
        // Safe UTF-8 truncation for logging (take first 100 chars, not bytes)
        let log_preview: String = result.chars().take(100).collect();
        let truncated = result.chars().count() > 100;
        info!("[GEMINI] ✅ Transcription successful: \"{}{}\"", 
            log_preview, if truncated { "..." } else { "" });

        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_creation() {
        let client = GeminiClient::new("test-key".to_string());
        assert_eq!(client.model, "gemini-2.0-flash");
    }

    #[test]
    fn test_custom_model() {
        let client = GeminiClient::with_model("test-key".to_string(), "gemini-1.5-flash".to_string());
        assert_eq!(client.model, "gemini-1.5-flash");
    }
}
