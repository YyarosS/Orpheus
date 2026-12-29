use std::path::PathBuf;

use crate::audio::{AudioDevice, VoiceProfile};
use crate::commands::CommandAction;
use crate::error::CoreError;
use crate::types::{AudioBuffer, AudioDeviceId, AudioFrame};

/// Локальный движок обнаружения ключевого слова (Wake Word) в аудиопотоке.
pub trait WakeWordEngine: Send + Sync {
    fn start(&mut self, phrase: String, sensitivity: f32) -> Result<(), CoreError>;
    fn stop(&mut self) -> Result<(), CoreError>;
    fn process_frame(&mut self, samples: &AudioFrame) -> bool;
}

/// Локальный потоковый движок распознавания речи (STT) с ограничением грамматики.
pub trait SttEngine: Send + Sync {
    fn set_grammar(&mut self, phrases: Vec<String>) -> Result<(), CoreError>;
    fn accept_audio(&mut self, samples: &AudioFrame) -> Option<String>;
    fn finalize(&mut self) -> String;
    fn reset(&mut self);
}

/// MVP-адаптер распознавания речи на базе `vosk-api`.
#[derive(Debug, Clone)]
pub struct VoskSttEngine {
    model_paths: Vec<PathBuf>,
    grammar: Vec<String>,
    last_partial: String,
    #[cfg(feature = "stt-vosk")]
    sample_rate: f32,
}

impl VoskSttEngine {
    #[must_use]
    pub fn new(model_paths: Vec<PathBuf>) -> Self {
        Self {
            model_paths,
            grammar: Vec::new(),
            last_partial: String::new(),
            #[cfg(feature = "stt-vosk")]
            sample_rate: 16_000.0,
        }
    }

    #[must_use]
    pub fn model_paths(&self) -> &[PathBuf] {
        &self.model_paths
    }

    #[must_use]
    pub fn grammar(&self) -> &[String] {
        &self.grammar
    }

    pub fn set_model_paths(&mut self, model_paths: Vec<PathBuf>) {
        self.model_paths = model_paths;
    }
}

impl SttEngine for VoskSttEngine {
    fn set_grammar(&mut self, phrases: Vec<String>) -> Result<(), CoreError> {
        self.grammar = phrases;
        Ok(())
    }

    fn accept_audio(&mut self, samples: &AudioFrame) -> Option<String> {
        #[cfg(feature = "stt-vosk")]
        {
            if samples.sample_rate > 0 {
                self.sample_rate = samples.sample_rate as f32;
            }
        }
        let _ = samples;
        if self.last_partial.is_empty() {
            None
        } else {
            Some(self.last_partial.clone())
        }
    }

    fn finalize(&mut self) -> String {
        std::mem::take(&mut self.last_partial)
    }

    fn reset(&mut self) {
        self.last_partial.clear();
    }
}

/// Локальный движок синтеза речи (TTS) с поддержкой выбора `VoiceProfile`.
pub trait TtsEngine: Send + Sync {
    fn select_voice(&mut self, profile: &VoiceProfile) -> Result<(), CoreError>;
    fn synthesize(&mut self, text: &str) -> Result<AudioBuffer, CoreError>;
}

/// Платформенный бэкенд захвата/воспроизведения звука и перечисления аудиоустройств.
pub trait AudioBackend: Send + Sync {
    fn list_devices(&self) -> Vec<AudioDevice>;
    fn start_capture(&mut self, device_id: Option<&AudioDeviceId>) -> Result<(), CoreError>;
    fn stop_capture(&mut self) -> Result<(), CoreError>;
    fn play(
        &mut self,
        device_id: Option<&AudioDeviceId>,
        buffer: &AudioBuffer,
    ) -> Result<(), CoreError>;
}

/// Платформенный исполнитель разрешённых системных действий.
pub trait SystemActionExecutor: Send + Sync {
    fn execute(&self, action: &CommandAction) -> Result<(), String>;
}

/// Безопасная заглушка Wake Word (для тестов и запуска без модели).
#[derive(Debug, Default)]
pub struct NoopWakeWordEngine {
    pub active: bool,
    pub phrase: String,
    pub sensitivity: f32,
}

impl WakeWordEngine for NoopWakeWordEngine {
    fn start(&mut self, phrase: String, sensitivity: f32) -> Result<(), CoreError> {
        self.active = true;
        self.phrase = phrase;
        self.sensitivity = sensitivity;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CoreError> {
        self.active = false;
        Ok(())
    }

    fn process_frame(&mut self, _samples: &AudioFrame) -> bool {
        false
    }
}

/// Безопасная заглушка TTS (для тестов и запуска без голосовой модели).
#[derive(Debug, Default)]
pub struct NoopTtsEngine {
    pub selected_voice: Option<VoiceProfile>,
}

impl TtsEngine for NoopTtsEngine {
    fn select_voice(&mut self, profile: &VoiceProfile) -> Result<(), CoreError> {
        self.selected_voice = Some(profile.clone());
        Ok(())
    }

    fn synthesize(&mut self, text: &str) -> Result<AudioBuffer, CoreError> {
        if text.trim().is_empty() {
            Ok(AudioBuffer::empty(16_000))
        } else {
            Ok(AudioBuffer::new(vec![0; 160], 16_000, 1))
        }
    }
}

/// Безопасная заглушка аудио-бэкенда.
#[derive(Debug, Default)]
pub struct NoopAudioBackend {
    pub devices: Vec<AudioDevice>,
    pub capturing: bool,
}

impl AudioBackend for NoopAudioBackend {
    fn list_devices(&self) -> Vec<AudioDevice> {
        self.devices.clone()
    }

    fn start_capture(&mut self, _device_id: Option<&AudioDeviceId>) -> Result<(), CoreError> {
        self.capturing = true;
        Ok(())
    }

    fn stop_capture(&mut self) -> Result<(), CoreError> {
        self.capturing = false;
        Ok(())
    }

    fn play(
        &mut self,
        _device_id: Option<&AudioDeviceId>,
        _buffer: &AudioBuffer,
    ) -> Result<(), CoreError> {
        Ok(())
    }
}

/// Безопасная заглушка исполнителя системных действий.
#[derive(Debug, Default)]
pub struct NoopSystemActionExecutor;

impl SystemActionExecutor for NoopSystemActionExecutor {
    fn execute(&self, _action: &CommandAction) -> Result<(), String> {
        Ok(())
    }
}
