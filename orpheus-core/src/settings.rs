use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::types::{AudioDeviceId, Locale, ModelId, Timestamp, VoiceId};

/// Настройки активации помощника.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivationSettings {
    pub wake_word_enabled: bool,
    pub wake_word_phrase: String,
    pub sensitivity: f32,
}

impl Default for ActivationSettings {
    fn default() -> Self {
        Self {
            wake_word_enabled: true,
            wake_word_phrase: "orpheus".to_owned(),
            sensitivity: 0.5,
        }
    }
}

/// Настройки аудиоустройств и голоса помощника.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSettings {
    pub input_device_id: Option<AudioDeviceId>,
    pub output_device_id: Option<AudioDeviceId>,
    pub auto_switch_input_on_headset: bool,
    pub auto_switch_output_on_headset: bool,
    pub voice_profile_id: Option<VoiceId>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            input_device_id: None,
            output_device_id: None,
            auto_switch_input_on_headset: true,
            auto_switch_output_on_headset: true,
            voice_profile_id: None,
        }
    }
}

/// Режим выбора языка распознавания и озвучивания.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LanguageMode {
    #[default]
    SystemDefault,
    Manual(Locale),
}

/// Настройки языка и активных моделей.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LanguageSettings {
    pub mode: LanguageMode,
    pub active_models: Vec<ModelId>,
}

/// Режим темы оформления UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Фактическая системная тема ОС.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ResolvedTheme {
    #[default]
    Light,
    Dark,
}

/// Настройки внешнего вида.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AppearanceSettings {
    pub theme: ThemeMode,
}

/// Состояние видимости приложения (трей / фон / активное окно).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VisibilityState {
    #[default]
    Visible,
    Minimized,
    HiddenInTray,
    Background,
}

/// Настройки фоновой работы.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundSettings {
    pub autostart: bool,
    pub minimize_to_tray_or_background: bool,
    pub listening_paused: bool,
}

impl Default for BackgroundSettings {
    fn default() -> Self {
        Self {
            autostart: false,
            minimize_to_tray_or_background: true,
            listening_paused: false,
        }
    }
}

/// Политика адаптации под режим энергопотребления.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerAdaptationPolicy {
    FullPerformance,
    ReducedWakeWordDutyCycle,
    PauseWakeWord,
}

/// Настройки энергопотребления.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerSettings {
    pub disable_power_optimization: bool,
    pub battery_policy: PowerAdaptationPolicy,
    pub power_saver_policy: PowerAdaptationPolicy,
}

impl Default for PowerSettings {
    fn default() -> Self {
        Self {
            disable_power_optimization: false,
            battery_policy: PowerAdaptationPolicy::ReducedWakeWordDutyCycle,
            power_saver_policy: PowerAdaptationPolicy::PauseWakeWord,
        }
    }
}

/// Текущий режим питания устройства.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PowerState {
    #[default]
    AcPower,
    Battery,
    PowerSaver,
}

/// Корневая структура пользовательских настроек.
/// Реализует `Default` — неудаляемый базовый набор параметров для сброса настроек.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AppSettings {
    pub activation: ActivationSettings,
    pub audio: AudioSettings,
    pub language: LanguageSettings,
    pub appearance: AppearanceSettings,
    pub background: BackgroundSettings,
    pub power: PowerSettings,
}

/// Контейнер для импорта и экспорта настроек приложения.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsBundle {
    pub schema_version: u32,
    pub exported_at: Timestamp,
    pub settings: AppSettings,
}

impl SettingsBundle {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    #[must_use]
    pub fn new(settings: AppSettings) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            exported_at: Utc::now(),
            settings,
        }
    }
}

/// Предупреждение при мягкой адаптации импортируемых настроек под текущее устройство.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SettingsImportWarning {
    MissingInputDeviceFallback { device_id: AudioDeviceId },
    MissingOutputDeviceFallback { device_id: AudioDeviceId },
    MissingModelSkipped { model_id: ModelId },
    MissingVoiceProfileFallback { voice_id: VoiceId },
    InvalidSensitivityClamped { original: f32, clamped: f32 },
}

/// Результат валидации и применения импорта настроек.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SettingsImportReport {
    pub applied: bool,
    pub warnings: Vec<SettingsImportWarning>,
}

/// Возвращает стандартный путь к файлу настроек приложения в каталоге конфигурации ОС
/// (например, `$XDG_CONFIG_HOME/orpheus/settings.json` или `~/.config/orpheus/settings.json`).
#[must_use]
pub fn default_settings_path() -> Option<PathBuf> {
    ProjectDirs::from("io", "orpheus", "orpheus")
        .map(|dirs| dirs.config_dir().join("settings.json"))
}

/// Сохраняет пользовательские настройки в JSON-файл в формате `SettingsBundle`.
/// При необходимости создаёт родительские директории.
pub fn save_settings_file(path: &Path, settings: &AppSettings) -> Result<(), CoreError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let bundle = SettingsBundle::new(settings.clone());
    let json = serde_json::to_string_pretty(&bundle)?;

    let tmp_path = path.with_extension("json.tmp");
    if fs::write(&tmp_path, &json).is_ok() && fs::rename(&tmp_path, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&tmp_path);
    fs::write(path, json)?;
    Ok(())
}

/// Загружает пользовательские настройки из JSON-файла (`SettingsBundle`).
pub fn load_settings_file(path: &Path) -> Result<AppSettings, CoreError> {
    let raw = fs::read_to_string(path)?;
    let bundle: SettingsBundle = serde_json::from_str(&raw)?;
    if bundle.schema_version != SettingsBundle::CURRENT_SCHEMA_VERSION {
        return Err(CoreError::UnsupportedSchemaVersion(bundle.schema_version));
    }

    let mut settings = bundle.settings;
    if settings.activation.sensitivity.is_nan() {
        settings.activation.sensitivity = 0.5;
    } else {
        settings.activation.sensitivity = settings.activation.sensitivity.clamp(0.0, 1.0);
    }
    Ok(settings)
}
