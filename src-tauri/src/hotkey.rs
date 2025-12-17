//! Global hotkey detection using rdev
//! 
//! Listens for configurable mouse buttons or keyboard keys to trigger recording.

use log::{debug, error, info};
use rdev::{listen, Button, Event, EventType, Key};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};

/// Events emitted by the hotkey manager
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// Hotkey was pressed (start recording)
    Pressed,
    /// Hotkey was released (stop recording)
    Released,
}

/// Configuration for the trigger key/button
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", content = "value")]
pub enum TriggerConfig {
    /// Mouse button by ID (4=XButton1, 5=XButton2, etc.)
    MouseButton(u8),
    /// Keyboard key by name
    Key(String),
    /// Modifier combo (e.g. Ctrl+Space)
    Combo { modifier: String, key: String },
}

impl Default for TriggerConfig {
    fn default() -> Self {
        // Default: Ctrl+Space
        TriggerConfig::Combo { 
            modifier: "Control".to_string(), 
            key: "Space".to_string() 
        }
    }
}

impl TriggerConfig {
    /// Get human-readable name for this trigger
    #[allow(dead_code)]
    pub fn display_name(&self) -> String {
        match self {
            TriggerConfig::MouseButton(4) => "Mouse Side Back (XButton1)".to_string(),
            TriggerConfig::MouseButton(5) => "Mouse Side Forward (XButton2)".to_string(),
            TriggerConfig::MouseButton(n) => format!("Mouse Button {}", n),
            TriggerConfig::Key(k) => format!("Key: {}", k),
            TriggerConfig::Combo { modifier, key } => format!("Combo: {} + {}", modifier, key),
        }
    }
}

/// Get list of available triggers for UI
pub fn get_available_triggers() -> Vec<(TriggerConfig, String)> {
    vec![
        (TriggerConfig::MouseButton(5), "Mouse Side Forward (XButton2)".to_string()),
        (TriggerConfig::MouseButton(4), "Mouse Side Back (XButton1)".to_string()),
        (TriggerConfig::MouseButton(8), "Mouse Button 8".to_string()),
        (TriggerConfig::MouseButton(9), "Mouse Button 9".to_string()),
        (TriggerConfig::Key("F9".to_string()), "F9".to_string()),
        (TriggerConfig::Key("F10".to_string()), "F10".to_string()),
        (TriggerConfig::Key("F11".to_string()), "F11".to_string()),
        (TriggerConfig::Key("F12".to_string()), "F12".to_string()),
        (TriggerConfig::Key("F2".to_string()), "F2".to_string()),
        (TriggerConfig::Combo { modifier: "Control".to_string(), key: "Space".to_string() }, "Ctrl + Space".to_string()),
        (TriggerConfig::Key("ScrollLock".to_string()), "Scroll Lock".to_string()),
        (TriggerConfig::Key("Pause".to_string()), "Pause/Break".to_string()),
    ]
}

/// Manages global hotkey detection
#[allow(dead_code)]
pub struct HotkeyManager {
    receiver: Receiver<HotkeyEvent>,
    trigger_config: Arc<RwLock<TriggerConfig>>,
    _thread_handle: JoinHandle<()>,
}

impl HotkeyManager {
    /// Create a new hotkey manager with default trigger (mouse side button)
    pub fn new() -> Self {
        Self::with_trigger(TriggerConfig::default())
    }

    /// Create a new hotkey manager with specified trigger
    pub fn with_trigger(trigger: TriggerConfig) -> Self {
        Self::with_shared_trigger(Arc::new(RwLock::new(trigger)))
    }

    /// Create a new hotkey manager with a shared trigger config (for external dynamic updates)
    pub fn with_shared_trigger(trigger_config: Arc<RwLock<TriggerConfig>>) -> Self {
        info!("[HOTKEY] Creating HotkeyManager with trigger: {:?}", 
              trigger_config.read().map(|t| format!("{:?}", *t)).unwrap_or_default());
        
        let (sender, receiver) = mpsc::channel();
        let trigger_clone = Arc::clone(&trigger_config);
        
        let thread_handle = thread::spawn(move || {
            info!("[HOTKEY] Listener thread started");
            Self::run_listener(sender, trigger_clone);
        });

        info!("[HOTKEY] ✅ HotkeyManager created");
        
        Self {
            receiver,
            trigger_config,
            _thread_handle: thread_handle,
        }
    }

    /// Update the trigger configuration
    #[allow(dead_code)]
    pub fn set_trigger(&self, trigger: TriggerConfig) {
        info!("[HOTKEY] Updating trigger to: {:?}", trigger);
        if let Ok(mut config) = self.trigger_config.write() {
            *config = trigger;
        }
    }

    /// Get current trigger configuration
    #[allow(dead_code)]
    pub fn get_trigger(&self) -> TriggerConfig {
        self.trigger_config.read()
            .map(|c| c.clone())
            .unwrap_or_default()
    }

    /// Try to receive a hotkey event without blocking
    #[allow(dead_code)]
    pub fn try_recv(&self) -> Option<HotkeyEvent> {
        self.receiver.try_recv().ok()
    }

    /// Receive a hotkey event, blocking until one is available
    pub fn recv(&self) -> Option<HotkeyEvent> {
        match self.receiver.recv() {
            Ok(event) => {
                info!("[HOTKEY] Received event: {:?}", event);
                Some(event)
            },
            Err(e) => {
                error!("[HOTKEY] recv error: {}", e);
                None
            }
        }
    }

    fn run_listener(sender: Sender<HotkeyEvent>, trigger_config: Arc<RwLock<TriggerConfig>>) {
        // Track modifier states locally in the closure
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;

        let callback = move |event: Event| {
            let config = trigger_config.read().ok();
            
            // Update modifier states
            match event.event_type {
                EventType::KeyPress(Key::ControlLeft) | EventType::KeyPress(Key::ControlRight) => ctrl = true,
                EventType::KeyRelease(Key::ControlLeft) | EventType::KeyRelease(Key::ControlRight) => ctrl = false,
                EventType::KeyPress(Key::ShiftLeft) | EventType::KeyPress(Key::ShiftRight) => shift = true,
                EventType::KeyRelease(Key::ShiftLeft) | EventType::KeyRelease(Key::ShiftRight) => shift = false,
                EventType::KeyPress(Key::Alt) | EventType::KeyPress(Key::AltGr) => alt = true,
                EventType::KeyRelease(Key::Alt) | EventType::KeyRelease(Key::AltGr) => alt = false,
                _ => {}
            }

            match event.event_type {
                // Mouse button events
                EventType::ButtonPress(ref button) => {
                    debug!("[HOTKEY] Button pressed: {:?}", button);
                    if let Some(ref cfg) = config {
                        if Self::is_trigger_button(button, cfg) {
                            info!("[HOTKEY] 🎤 TRIGGER PRESSED - Start recording");
                            let _ = sender.send(HotkeyEvent::Pressed);
                        }
                    }
                }
                EventType::ButtonRelease(ref button) => {
                    debug!("[HOTKEY] Button released: {:?}", button);
                    if let Some(ref cfg) = config {
                        if Self::is_trigger_button(button, cfg) {
                            info!("[HOTKEY] 🛑 TRIGGER RELEASED - Stop recording");
                            let _ = sender.send(HotkeyEvent::Released);
                        }
                    }
                }
                // Keyboard key events
                EventType::KeyPress(ref key) => {
                    debug!("[HOTKEY] Key pressed: {:?} [Modifiers - Ctrl: {}, Shift: {}, Alt: {}]", key, ctrl, shift, alt);
                    if let Some(ref cfg) = config {
                        if Self::is_trigger_key(key, cfg, ctrl, shift, alt) {
                            info!("[HOTKEY] 🎤 KEY TRIGGER PRESSED - Start recording");
                            let _ = sender.send(HotkeyEvent::Pressed);
                        }
                    }
                }
                EventType::KeyRelease(ref key) => {
                    debug!("[HOTKEY] Key released: {:?}", key);
                    // IMPORTANT: If we release a key that part of a combo, stop recording.
                    // Or if we release the trigger key.
                    if let Some(ref cfg) = config {
                        if Self::is_trigger_release(key, cfg, ctrl, shift, alt) {
                            info!("[HOTKEY] 🛑 KEY TRIGGER RELEASED - Stop recording");
                            let _ = sender.send(HotkeyEvent::Released);
                        }
                    }
                }
                _ => {}
            }
        };

        info!("[HOTKEY] Starting rdev::listen()...");
        if let Err(error) = listen(callback) {
            error!("[HOTKEY] ❌ Listener error: {:?}", error);
        }
    }

    /// Check if this button matches the trigger config
    fn is_trigger_button(button: &Button, config: &TriggerConfig) -> bool {
        match config {
            TriggerConfig::MouseButton(n) => {
                matches!(button, Button::Unknown(id) if *id == *n)
            }
            _ => false,
        }
    }

    /// Check if this key matches the trigger config (PRESSED)
    fn is_trigger_key(key: &Key, config: &TriggerConfig, ctrl: bool, shift: bool, alt: bool) -> bool {
        match config {
            TriggerConfig::Key(key_name) => {
                // Regular key match (ignore modifiers for single key trigger for simplicity?
                // Or require no modifiers? Usually single key F9 ignores modifiers.)
                format!("{:?}", key).eq_ignore_ascii_case(key_name)
            }
            TriggerConfig::Combo { modifier, key: key_name } => {
                let mod_ok = match modifier.as_str() {
                    "Control" => ctrl,
                    "Shift" => shift,
                    "Alt" => alt,
                    _ => false,
                };
                if !mod_ok { return false; }
                format!("{:?}", key).eq_ignore_ascii_case(key_name)
            }
            _ => false,
        }
    }
    
    /// Check if this release event should stop recording
    fn is_trigger_release(key: &Key, config: &TriggerConfig, _ctrl: bool, _shift: bool, _alt: bool) -> bool {
        match config {
            TriggerConfig::Key(key_name) => {
                format!("{:?}", key).eq_ignore_ascii_case(key_name)
            }
            TriggerConfig::Combo { modifier: _, key: key_name } => {
                // If the main key (Space) is released, stop.
                // NOTE: If Control is released while Space is held, we also might want to stop? 
                // But usually "Hold Space" is the trigger. 
                // If I release Control, the combo is broken.
                // Let's stop if the specific key is released.
                format!("{:?}", key).eq_ignore_ascii_case(key_name)
                // Note: We don't check 'ctrl' here because if I release the key, I want to stop regardless of modifier state.
            }
            _ => false,
        }
    }
}

impl Default for HotkeyManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hotkey_event_equality() {
        assert_eq!(HotkeyEvent::Pressed, HotkeyEvent::Pressed);
        assert_ne!(HotkeyEvent::Pressed, HotkeyEvent::Released);
    }

    #[test]
    fn test_trigger_config_default() {
        let config = TriggerConfig::default();
        assert_eq!(config, TriggerConfig::Key("F9".to_string()));
    }

    #[test]
    fn test_trigger_display_name() {
        assert_eq!(TriggerConfig::MouseButton(5).display_name(), "Mouse Side Forward (XButton2)");
        assert_eq!(TriggerConfig::Key("F9".to_string()).display_name(), "Key: F9");
    }

    #[test]
    fn test_available_triggers() {
        let triggers = get_available_triggers();
        assert!(!triggers.is_empty());
    }
}
