use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::audio::{AudioDevice, AudioDirection, AudioRouteChangeReason, ModelStatus};
use crate::commands::{ImportReport, VoiceCommand};
use crate::security::SecurityViolation;
use crate::settings::{
    AppSettings, BackgroundSettings, LanguageMode, PowerSettings, PowerState, ResolvedTheme,
    SettingsImportReport, ThemeMode, VisibilityState,
};
use crate::state::AssistantState;
use crate::types::{AudioDeviceId, CommandId, Locale, ModelId, VoiceId};

/// Входящие действия в ядро (`UI / ОС -> OrpheusCore`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CoreInput {
    // Жизненный цикл и прослушивание
    ActivateManually,
    PauseListening,
    ResumeListening,

    // Управление командами
    CreateCommand(VoiceCommand),
    UpdateCommand(VoiceCommand),
    DeleteCommand(CommandId),
    SetCommandEnabled { id: CommandId, enabled: bool },
    ImportCommands(PathBuf),
    ExportCommands(PathBuf),

    // Настройки
    UpdateSettings(AppSettings),
    ResetSettingsToDefaults,
    ImportSettings(PathBuf),
    ExportSettings(PathBuf),
    SelectInputDevice(Option<AudioDeviceId>),
    SelectOutputDevice(Option<AudioDeviceId>),
    SetAutoSwitchInputOnHeadset(bool),
    SetAutoSwitchOutputOnHeadset(bool),
    SelectVoiceProfile(VoiceId),
    SetLanguageMode(LanguageMode),
    SetActiveModels(Vec<ModelId>),
    SetTheme(ThemeMode),
    UpdateBackgroundSettings(BackgroundSettings),
    SetDisablePowerOptimization(bool),
    UpdatePowerSettings(PowerSettings),

    // Системные сигналы ОС (от платформенных адаптеров)
    AudioDeviceConnected(AudioDevice),
    AudioDeviceDisconnected(AudioDeviceId),
    AudioDevicesRefreshed(Vec<AudioDevice>),
    PowerStateChanged(PowerState),
    SystemLocaleChanged(Locale),
    SystemThemeChanged(ResolvedTheme),
    AppVisibilityChanged(VisibilityState),
}

/// Исходящие события ядра (`OrpheusCore -> UI`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CoreEvent {
    // Жизненный цикл и распознавание
    StateChanged {
        from: AssistantState,
        to: AssistantState,
        is_activation_locked: bool,
    },
    WakeWordDetected,
    PartialSpeechRecognized(String),
    FinalSpeechRecognized(String),

    // Команды и выполнение
    CommandMatched(CommandId),
    CommandNotRecognized(String),
    CommandExecuted(CommandId),
    CommandExecutionFailed {
        command_id: CommandId,
        reason: String,
    },
    CommandsUpdated,
    ImportCompleted(ImportReport),
    ImportFailed(String),
    ExportCompleted(PathBuf),
    ExportFailed(String),

    // Безопасность
    ProtectedAppBlocked(SecurityViolation),

    // Аудио, модели и настройки
    SettingsUpdated(AppSettings),
    SettingsImportCompleted(SettingsImportReport),
    SettingsImportFailed(String),
    SettingsExportCompleted(PathBuf),
    SettingsExportFailed(String),
    AudioDevicesUpdated {
        inputs: Vec<AudioDevice>,
        outputs: Vec<AudioDevice>,
    },
    AudioRouteChanged {
        direction: AudioDirection,
        device_id: Option<AudioDeviceId>,
        reason: AudioRouteChangeReason,
    },
    AudioError(String),
    ModelStatusChanged {
        model_id: ModelId,
        status: ModelStatus,
    },
    PowerProfileApplied {
        power_state: PowerState,
        optimization_active: bool,
    },
}
