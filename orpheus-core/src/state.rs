use serde::{Deserialize, Serialize};

use crate::settings::{AppSettings, PowerState};
use crate::types::AudioDeviceId;

/// Состояния детерминированной машины состояний жизненного цикла команды.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AssistantState {
    /// Ожидание активации; кнопка активации разблокирована.
    #[default]
    Idle,
    /// Фоновое прослушивание приостановлено пользователем или политикой энергосбережения.
    Paused,
    /// Активный захват речи; кнопка активации заблокирована.
    Listening,
    /// Потоковое распознавание речи по грамматике активных команд; кнопка заблокирована.
    Recognizing,
    /// Проверка безопасности и выполнение действия; кнопка заблокирована.
    Executing,
    /// Синтез и воспроизведение голосового ответа (TTS); кнопка заблокирована.
    Speaking,
}

impl AssistantState {
    /// Строгая функция блокировки кнопки активации от текущего состояния.
    #[must_use]
    pub const fn is_activation_locked(self) -> bool {
        matches!(
            self,
            Self::Listening | Self::Recognizing | Self::Executing | Self::Speaking
        )
    }

    /// Проверяет допустимость перехода между состояниями согласно `Architecture.md` и `UML.md`.
    #[must_use]
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Idle, Self::Paused | Self::Listening)
                | (Self::Paused, Self::Idle | Self::Listening)
                | (Self::Listening, Self::Recognizing | Self::Idle)
                | (Self::Recognizing, Self::Executing | Self::Speaking | Self::Idle)
                | (Self::Executing, Self::Speaking | Self::Idle)
                | (Self::Speaking, Self::Idle)
        )
    }
}

/// Актуальный снимок состояния ядра для тонкого UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoreSnapshot {
    pub state: AssistantState,
    pub is_activation_locked: bool,
    #[serde(default)]
    pub is_first_launch: bool,
    pub active_input_device: Option<AudioDeviceId>,
    pub active_output_device: Option<AudioDeviceId>,
    pub power_state: PowerState,
    pub power_optimization_active: bool,
    pub settings: AppSettings,
}
