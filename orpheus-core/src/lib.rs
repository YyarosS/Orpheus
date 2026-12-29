//! `orpheus-core` — единое ядро бизнес-логики, машины состояний, политики безопасности
//! и локального аудио-пайплайна голосового помощника Orpheus.

pub mod audio;
pub mod commands;
pub mod contract;
pub mod core;
pub mod engines;
pub mod error;
pub mod security;
pub mod settings;
pub mod state;
pub mod types;

pub use audio::{
    AudioDevice, AudioDeviceKind, AudioDirection, AudioRouteChangeReason, ModelKind, ModelStatus,
    VoiceModel, VoiceProfile,
};
pub use commands::{
    AppTarget, CommandAction, CommandBundle, HotkeyModifier, ImportReport, ImportValidationError,
    SystemActionKind, TriggerPhrase, VoiceCommand, contains_keyword, default_commands_path,
    load_commands_file, normalize_phrase, save_commands_file, validate_command,
};
pub use contract::{CoreEvent, CoreInput};
pub use core::OrpheusCore;
pub use engines::{
    AudioBackend, NoopAudioBackend, NoopSystemActionExecutor, NoopTtsEngine, NoopWakeWordEngine,
    SttEngine, SystemActionExecutor, TtsEngine, VoskSttEngine, WakeWordEngine,
};
pub use error::CoreError;
pub use security::{
    AppMatcher, ProtectedAppRegistry, ProtectedAppRule, ProtectedCategory, SecurityCheckStage,
    SecurityViolation,
};
pub use settings::{
    ActivationSettings, AppSettings, AppearanceSettings, AudioSettings, BackgroundSettings,
    LanguageMode, LanguageSettings, PowerAdaptationPolicy, PowerSettings, PowerState,
    ResolvedTheme, SettingsBundle, SettingsImportReport, SettingsImportWarning, ThemeMode,
    VisibilityState, default_settings_path, load_settings_file, save_settings_file,
};
pub use state::{AssistantState, CoreSnapshot};
pub use types::{
    AudioBuffer, AudioDeviceId, AudioFrame, CommandId, Locale, ModelId, Timestamp, VoiceId,
};
