# 🎙️ Dictator

**Voice-to-text transcription with Gemini AI** — Push button, speak, get clean text instantly!

[![Windows](https://img.shields.io/badge/Windows-10%2B-0078D6?logo=windows)](https://github.com)
[![Tauri](https://img.shields.io/badge/Tauri-2.0-FFC131?logo=tauri)](https://tauri.app)
[![Gemini](https://img.shields.io/badge/Google_Gemini-AI-4285F4?logo=google)](https://ai.google.dev)
[![Rust](https://img.shields.io/badge/Rust-Backend-000000?logo=rust)](https://www.rust-lang.org)
[![TypeScript](https://img.shields.io/badge/TypeScript-Frontend-3178C6?logo=typescript)](https://www.typescriptlang.org)

> **Voice typing, speech-to-text, dictation software for Windows** powered by Google's Gemini AI. Alternative to Dragon NaturallySpeaking, Windows Speech Recognition, and Whisper.

## ✨ Features

- 🎤 **Push-to-Talk** — Hold hotkey, speak, release to transcribe
- 🤖 **Gemini AI Transcription** — Accurate multilingual speech recognition
- ✏️ **Smart Text Cleanup** — Removes filler words (um, uh, like, ну, типа)
- 📋 **Auto Paste** — Text copied and pasted automatically
- 🔑 **Multiple API Keys** — Fallback on quota limits (429 errors)
- 🌍 **Multilingual** — Russian, English, Spanish support
- 💾 **Portable Mode** — No installation, config saved next to EXE

## 🚀 Quick Start

1. Download `Dictator.exe` from [Releases](https://github.com/username/Dictator/releases)
2. Get free [Gemini API Key](https://aistudio.google.com/apikey)
3. Run, enter API key, press **Ctrl+Space** and speak!

## ⚙️ Settings

| Setting | Description |
|---------|-------------|
| **Model** | gemini-2.5-flash-lite, gemini-2.0-flash, gemini-1.5-pro |
| **Trigger** | Ctrl+Space, Mouse Side Button, custom key |
| **Microphone** | Select input device |
| **System Prompt** | Customize AI instructions |

## 🛠️ Tech Stack

- **Frontend**: React, TypeScript, Vite
- **Backend**: Rust, Tauri 2.0
- **Audio**: cpal (cross-platform audio)
- **AI**: Google Gemini API (speech-to-text, NLP)
- **Hotkeys**: rdev (global keyboard/mouse hooks)

## 💾 Portable Mode

All settings stored in `config.json` next to executable — copy folder anywhere!

```
Dictator/
├── Dictator.exe
└── config.json   # API keys, settings
```

## 🔧 Build from Source

```bash
# Prerequisites: Node.js, Rust, Bun (or npm)

# Install dependencies
bun install

# Development
bun run tauri dev

# Production build
bun run tauri build
```

Output: `src-tauri/target/release/Dictator.exe`

## 📦 Requirements

- Windows 10/11 (64-bit)
- [Gemini API Key](https://aistudio.google.com/apikey) (free tier available)
- Microphone

## 🔑 Keywords

`voice-to-text` `speech-to-text` `dictation` `transcription` `voice-typing` `gemini-api` `tauri` `rust` `typescript` `windows` `voice-recognition` `speech-recognition` `ai-transcription` `whisper-alternative` `dragon-alternative` `voice-input` `audio-transcription` `multilingual` `russian` `english`

## 📄 License

MIT

---

<p align="center">
  <b>Star ⭐ if you find this useful!</b>
</p>
