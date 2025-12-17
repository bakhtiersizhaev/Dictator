import { useState, useEffect, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./App.css";

interface LogEntry {
  time: string;
  level: "info" | "warn" | "error" | "debug";
  message: string;
}

function App() {
  const [isRecording, setIsRecording] = useState(false);
  const isRecordingRef = useRef(false); // Ref to track recording state in listeners
  const [transcript, setTranscript] = useState("");
  const [transcriptHistory, setTranscriptHistory] = useState<string[]>([]);
  const [apiKey, setApiKey] = useState(""); // Current input/active key
  const [apiKeys, setApiKeys] = useState<string[]>([]); // List of all saved keys
  const [hasKey, setHasKey] = useState(false);
  const [status, setStatus] = useState("Ready");
  const [error, setError] = useState("");
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [showLogs, setShowLogs] = useState(true);

  // Settings
  const [models, setModels] = useState<[string, string][]>([]);
  const [selectedModel, setSelectedModel] = useState("gemini-2.0-flash");
  const [triggers, setTriggers] = useState<[string, string][]>([]);
  const [selectedTrigger, setSelectedTrigger] = useState("");
  const [devices, setDevices] = useState<string[]>([]);
  const [selectedDevice, setSelectedDevice] = useState<string>("Default");
  const [prompt, setPrompt] = useState("");
  const [showSettings, setShowSettings] = useState(false);

  const log = useCallback((level: LogEntry["level"], message: string) => {
    const entry: LogEntry = {
      time: new Date().toLocaleTimeString(),
      level,
      message,
    };
    console.log(`[${level.toUpperCase()}] ${message}`);
    setLogs((prev) => [...prev.slice(-99), entry]); // Keep last 100 logs
  }, []);

  const refreshModels = async () => {
    log("info", "Refreshing models from API...");
    try {
      const list = await invoke<[string, string][]>("list_models");
      setModels(list);
      log("info", `Loaded ${list.length} models`);
    } catch (e) {
      log("error", `Failed to load models: ${e}`);
    }
  };

  // Save all config to file (portable mode)
  const saveConfigToFile = useCallback(async (
    keys: string[],
    history: string[],
    model: string,
    device: string
  ) => {
    try {
      const config = {
        apiKeys: keys,
        transcriptHistory: history.slice(-50), // Keep last 50
        selectedModel: model,
        selectedDevice: device,
      };
      await invoke("save_config", { configJson: JSON.stringify(config, null, 2) });
      log("debug", "Config saved to file");
    } catch (e) {
      log("error", `Failed to save config: ${e}`);
    }
  }, [log]);

  useEffect(() => {
    const init = async () => {
      log("info", "App mounted, initializing...");

      // 1. Load config from file (portable mode)
      try {
        const configJson = await invoke<string>("load_config");
        const config = JSON.parse(configJson) as {
          apiKeys?: string[];
          transcriptHistory?: string[];
          selectedModel?: string;
          selectedDevice?: string;
        };

        if (config.apiKeys && config.apiKeys.length > 0) {
          setApiKeys(config.apiKeys);
          setApiKey(config.apiKeys[0]);
          await invoke("set_api_key", { apiKey: config.apiKeys[0] });
          setHasKey(true);
          log("info", `Loaded ${config.apiKeys.length} API keys from config`);
        }

        if (config.transcriptHistory) {
          setTranscriptHistory(config.transcriptHistory);
        }

        if (config.selectedModel) {
          setSelectedModel(config.selectedModel);
          await invoke("set_model", { model: config.selectedModel });
        }

        if (config.selectedDevice) {
          setSelectedDevice(config.selectedDevice);
          await invoke("set_audio_device", { device: config.selectedDevice });
        }

        // Migration from localStorage (one-time)
        if (!config.apiKeys || config.apiKeys.length === 0) {
          const oldKey = localStorage.getItem("gemini_api_key");
          if (oldKey) {
            await invoke("set_api_key", { apiKey: oldKey });
            setApiKey(oldKey);
            setApiKeys([oldKey]);
            setHasKey(true);
            log("info", "Migrated API key from localStorage");
            // Save to new config
            await invoke("save_config", {
              configJson: JSON.stringify({ apiKeys: [oldKey] })
            });
            localStorage.removeItem("gemini_api_key");
            localStorage.removeItem("gemini_api_keys");
          }
        }
      } catch (e) {
        log("error", `Failed to load config: ${e}`);
      }

      // 2. Load Models
      await refreshModels();

      // 3. Load Settings
      try {
        const model = await invoke<string>("get_model");
        setSelectedModel(model);

        const triggers = await invoke<[string, string][]>("list_triggers");
        setTriggers(triggers);

        const trigger = await invoke<string>("get_trigger");
        setSelectedTrigger(trigger);

        const p = await invoke<string>("get_prompt");
        setPrompt(p);

        const devices = await invoke<string[]>("list_audio_devices");
        setDevices(devices);
      } catch (e) {
        log("error", `Failed to load settings: ${e}`);
      }
    };

    init();
  }, [log]);

  useEffect(() => {
    if (!hasKey) return;

    log("info", "Setting up hotkey event listeners...");

    // Listen for hotkey events
    const unlistenPressed = listen("hotkey-pressed", () => {
      log("info", "🎤 Hotkey PRESSED - starting recording");
      handleStartRecording();
    });

    const unlistenReleased = listen("hotkey-released", () => {
      log("info", "🛑 Hotkey RELEASED - stopping recording");
      handleStopRecording();
    });

    return () => {
      log("debug", "Cleaning up listeners");
      unlistenPressed.then((fn) => fn());
      unlistenReleased.then((fn) => fn());
    };
  }, [hasKey, log]);

  const handleSaveApiKey = async () => {
    if (!apiKey.trim()) {
      setError("Please enter an API key");
      log("warn", "Empty API key submitted");
      return;
    }

    log("info", `Saving API key (${apiKey.length} chars)...`);

    try {
      const trimmedKey = apiKey.trim();

      // Add to keys array if not already there
      const newKeys = apiKeys.includes(trimmedKey) ? apiKeys : [...apiKeys, trimmedKey];
      setApiKeys(newKeys);
      // Save to file (portable mode)
      saveConfigToFile(newKeys, transcriptHistory, selectedModel, selectedDevice);

      await invoke("set_api_key", { apiKey: trimmedKey });

      setHasKey(true);
      setError("");
      setStatus("API key saved!");
      log("info", "✅ API key saved successfully");

      await refreshModels();
    } catch (e) {
      const errMsg = String(e);
      setError(errMsg);
      log("error", `Failed to save API key: ${errMsg}`);
    }
  };

  const addApiKey = () => {
    const newKey = apiKey.trim();
    if (!newKey) return;
    if (apiKeys.includes(newKey)) {
      setStatus("Key already exists");
      return;
    }
    const newKeys = [...apiKeys, newKey];
    setApiKeys(newKeys);
    saveConfigToFile(newKeys, transcriptHistory, selectedModel, selectedDevice);
    setApiKey("");
    setStatus("Key added to list");
    log("info", `Added key to list (now ${newKeys.length} keys)`);
  };

  const removeApiKey = (keyToRemove: string) => {
    const newKeys = apiKeys.filter(k => k !== keyToRemove);
    setApiKeys(newKeys);
    saveConfigToFile(newKeys, transcriptHistory, selectedModel, selectedDevice);
    log("info", `Removed key from list (now ${newKeys.length} keys)`);
    if (newKeys.length === 0) {
      setHasKey(false);
    }
  };

  const selectApiKey = async (key: string) => {
    setApiKey(key);
    try {
      await invoke("set_api_key", { apiKey: key });
      saveConfigToFile(apiKeys, transcriptHistory, selectedModel, selectedDevice);
      setStatus("Switched to selected key");
      log("info", "✅ Switched API key");
    } catch (e) {
      log("error", `Failed to switch key: ${e}`);
    }
  };

  const handleModelChange = async (model: string) => {
    log("info", `Changing model to: ${model}`);
    try {
      await invoke("set_model", { model });
      setSelectedModel(model);
      log("info", `✅ Model changed to: ${model}`);
    } catch (e) {
      log("error", `Failed to change model: ${e}`);
    }
  };

  const handleTriggerChange = async (triggerJson: string) => {
    log("info", `Changing trigger to: ${triggerJson}`);
    try {
      await invoke("set_trigger", { triggerJson });
      setSelectedTrigger(triggerJson);
      log("info", `✅ Trigger changed (restart may be required)`);
      setStatus("Trigger changed - restart app to apply");
    } catch (e) {
      log("error", `Failed to change trigger: ${e}`);
    }
  };

  const handleDeviceChange = async (device: string) => {
    log("info", `Changing audio device to: ${device}`);
    try {
      await invoke("set_audio_device", {
        deviceName: device === "Default" ? null : device
      });
      setSelectedDevice(device);
      log("info", `✅ Audio device changed`);
    } catch (e) {
      log("error", `Failed to change audio device: ${e}`);
    }
  };



  const handleSavePrompt = async () => {
    log("info", "Saving custom prompt...");
    try {
      await invoke("set_prompt", { prompt });
      setStatus("System prompt updated!");
      log("info", "✅ System prompt updated");
      setShowSettings(false);
    } catch (e) {
      log("error", `Failed to save prompt: ${e}`);
    }
  };

  const handleResetPrompt = async () => {
    if (!confirm("Reset prompt to default?")) return;

    log("info", "Resetting prompt...");
    try {
      const defaultPrompt = await invoke<string>("reset_prompt");
      setPrompt(defaultPrompt);
      setStatus("Prompt reset to default");
      log("info", "✅ Prompt reset");
    } catch (e) {
      log("error", `Failed to reset prompt: ${e}`);
    }
  };

  const handleStartRecording = async () => {
    if (!hasKey) {
      log("warn", "Cannot record - no API key");
      setError("Set API key first");
      return;
    }

    if (isRecordingRef.current) {
      log("debug", "Already recording, ignoring start");
      return;
    }

    log("info", "▶️ Calling start_recording...");

    try {
      await invoke("start_recording");
      setIsRecording(true);
      isRecordingRef.current = true;
      setStatus("Recording...");
      setError("");
      log("info", "✅ Recording started");
    } catch (e) {
      const errMsg = String(e);
      setError(errMsg);
      log("error", `Failed to start recording: ${errMsg}`);
    }
  };

  const handleStopRecording = async () => {
    if (!isRecordingRef.current) {
      log("debug", "Not recording, ignoring stop");
      return;
    }

    log("info", "⏹️ Calling stop_recording...");

    try {
      setStatus("Processing...");
      log("info", "Sending audio to Gemini...");

      // Reset state immediately to prevent double submits
      setIsRecording(false);
      isRecordingRef.current = false;

      const result = await invoke<string>("stop_recording");

      setTranscript(result);

      // Add to history and save to file
      const newHistory = [...transcriptHistory, result].slice(-20); // Keep last 20
      setTranscriptHistory(newHistory);
      saveConfigToFile(apiKeys, newHistory, selectedModel, selectedDevice);

      setStatus("Done! Text copied to clipboard.");
      log("info", `✅ Transcription complete: "${result.slice(0, 50)}${result.length > 50 ? "..." : ""}"`);
    } catch (e) {
      let errMsg = String(e);

      // Better error messages
      if (errMsg.includes("429") || errMsg.includes("RESOURCE_EXHAUSTED")) {
        errMsg = "⚠️ Quota exceeded (429). Please wait a moment or switch models.";
      } else if (errMsg.includes("API key not set")) {
        errMsg = "⚠️ API Key missing. Please set it in setup.";
      }

      setError(errMsg);
      // Already reset above, but ensure UI is consistent
      setIsRecording(false);
      isRecordingRef.current = false;
      setStatus("Error");
      log("error", `Failed: ${String(e).substring(0, 1000)}`);
    }
  };

  const clearLogs = () => {
    setLogs([]);
    log("info", "Logs cleared");
  };

  return (
    <main className="container">
      <h1>🎙️ Dictator</h1>
      <p className="subtitle">Voice-to-text with Gemini AI</p>

      {!hasKey ? (
        <div className="setup-section">
          <h2>Setup</h2>
          <p>Enter your Gemini API key to get started.</p>
          <div className="input-row">
            <input
              type="password"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
              placeholder="Gemini API key..."
              className="api-input"
            />
            <button onClick={handleSaveApiKey}>Save</button>
          </div>
          <p className="hint">
            Get your free API key at{" "}
            <a href="https://aistudio.google.com/apikey" target="_blank">
              Google AI Studio
            </a>
          </p>
        </div>
      ) : (
        <div className="main-section">
          {/* Settings Row */}
          <div className="settings-row">
            <div className="setting-item">
              <label>Model:</label>
              <select
                value={selectedModel}
                onChange={(e) => handleModelChange(e.target.value)}
              >
                {models.map(([id, name]) => (
                  <option key={id} value={id}>{name || id}</option>
                ))}
              </select>
              <button
                className="settings-btn"
                onClick={refreshModels}
                title="Refresh Models"
                style={{ width: '28px', height: '28px', fontSize: '1rem', marginLeft: '-5px' }}
              >
                🔄
              </button>
            </div>

            <div className="setting-item">
              <label>Trigger:</label>
              <select
                value={selectedTrigger}
                onChange={(e) => handleTriggerChange(e.target.value)}
              >
                {triggers.map(([json, name]) => (
                  <option key={json} value={json}>{name}</option>
                ))}
              </select>
            </div>

            <div className="setting-item">
              <label>Mic:</label>
              <select
                value={selectedDevice}
                onChange={(e) => handleDeviceChange(e.target.value)}
              >
                <option value="Default">Default Device</option>
                {devices.map((device) => (
                  <option key={device} value={device}>{device}</option>
                ))}
              </select>
            </div>

            <button
              className={`settings-btn ${showSettings ? 'active' : ''}`}
              onClick={() => setShowSettings(!showSettings)}
              title="System Prompt Settings"
            >
              ⚙️
            </button>
          </div>

          {showSettings && (
            <div className="prompt-settings">
              {/* API Keys Section */}
              <label>API Keys ({apiKeys.length}):</label>

              {/* Keys List */}
              <div className="keys-list">
                {apiKeys.length === 0 ? (
                  <p style={{ color: 'var(--text-muted)', fontSize: '0.8rem', fontStyle: 'italic' }}>
                    No keys saved yet
                  </p>
                ) : (
                  apiKeys.map((key, index) => (
                    <div key={index} className="key-item">
                      <span
                        className={`key-preview ${key === apiKey ? 'active' : ''}`}
                        onClick={() => selectApiKey(key)}
                        title="Click to select"
                      >
                        {key === apiKey ? '✓ ' : ''}{key.slice(0, 8)}...{key.slice(-4)}
                      </span>
                      <button
                        className="key-remove"
                        onClick={() => removeApiKey(key)}
                        title="Remove key"
                      >
                        ×
                      </button>
                    </div>
                  ))
                )}
              </div>

              {/* Add New Key */}
              <div className="input-row" style={{ marginTop: '0.5rem', marginBottom: '1rem' }}>
                <input
                  type="password"
                  value={apiKey}
                  onChange={(e) => setApiKey(e.target.value)}
                  placeholder="Add new API key..."
                  className="api-input"
                  style={{ flex: 1 }}
                />
                <button onClick={addApiKey} title="Add to list">+</button>
                <button onClick={handleSaveApiKey}>Set Active</button>
              </div>

              {/* System Prompt Section */}
              <label>System Prompt:</label>
              <textarea
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                placeholder="Enter system prompt for Gemini..."
                rows={10}
              />
              <div className="prompt-actions">
                <button onClick={handleSavePrompt}>Save Prompt</button>
                <button className="secondary" onClick={handleResetPrompt}>Reset to Default</button>
              </div>
            </div>
          )}

          <div className={`recording-indicator ${isRecording ? "active" : ""}`}>
            <div className="pulse-ring"></div>
            <div className="mic-icon">{isRecording ? "🔴" : "🎤"}</div>
          </div>

          <p className="status">{status}</p>

          <div className="controls">
            <button
              className={`record-btn ${isRecording ? "recording" : ""}`}
              onMouseDown={handleStartRecording}
              onMouseUp={handleStopRecording}
              onMouseLeave={() => isRecording && handleStopRecording()}
            >
              {isRecording ? "Release to Stop" : "Hold to Record"}
            </button>
          </div>

          <p className="hint">
            Or use configured trigger key/button
          </p>

          {transcript && (
            <div className="transcript">
              <h3>Transcript</h3>
              <p>{transcript}</p>
            </div>
          )}
        </div>
      )}

      {error && <p className="error">{error}</p>}

      {/* Debug Log Panel */}
      <div className="log-panel">
        <div className="log-header">
          <button onClick={() => setShowLogs(!showLogs)}>
            {showLogs ? "▼" : "▶"} Logs ({logs.length})
          </button>
          {showLogs && <button onClick={clearLogs}>Clear</button>}
        </div>
        {showLogs && (
          <div className="log-content">
            {logs.length === 0 ? (
              <p className="log-empty">No logs yet...</p>
            ) : (
              logs.map((entry, i) => (
                <div key={i} className={`log-entry log-${entry.level}`}>
                  <span className="log-time">{entry.time}</span>
                  <span className={`log-level`}>[{entry.level.toUpperCase()}]</span>
                  <span className="log-message">{entry.message}</span>
                </div>
              ))
            )}
          </div>
        )}
      </div>
    </main>
  );
}

export default App;
