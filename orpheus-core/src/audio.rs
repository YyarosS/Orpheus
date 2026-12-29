use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::types::{AudioDeviceId, Locale, ModelId, VoiceId};

/// Направление аудиоустройства.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioDirection {
    Input,
    Output,
}

/// Тип аудиоустройства (используется для автопереключения гарнитуры/наушников и возврата на встроенные).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioDeviceKind {
    BuiltIn,
    Headset,
    Headphones,
    Bluetooth,
    External,
}

impl AudioDeviceKind {
    /// Возвращает `true`, если устройство относится к гарнитуре/наушникам (включая Bluetooth).
    #[must_use]
    pub fn is_headset_or_headphones(self) -> bool {
        matches!(self, Self::Headset | Self::Headphones | Self::Bluetooth)
    }
}

/// Описание аудиоустройства.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevice {
    pub id: AudioDeviceId,
    pub name: String,
    pub direction: AudioDirection,
    pub kind: AudioDeviceKind,
    pub is_system_default: bool,
}

/// Причина изменения активного маршрута аудио.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioRouteChangeReason {
    ManualSelection,
    HeadsetConnectedAutoSwitch,
    HeadsetDisconnectedFallbackToBuiltIn,
    DeviceUnavailableFallback,
}

/// Тип локальной языковой/голосовой модели.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelKind {
    WakeWord,
    Stt,
    Tts,
}

/// Статус локальной модели.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStatus {
    Ready,
    Loading,
    Missing,
    Error(String),
}

/// Локальная языковая или голосовая модель.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceModel {
    pub id: ModelId,
    pub kind: ModelKind,
    pub languages: Vec<Locale>,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub status: ModelStatus,
}

/// Голосовой профиль синтеза речи (TTS).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceProfile {
    pub id: VoiceId,
    pub name: String,
    pub language: Locale,
    pub model_id: ModelId,
}
