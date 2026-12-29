use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::error::CoreError;
use crate::security::SecurityViolation;
use crate::types::{CommandId, Locale, Timestamp};

/// Нормализует текст фразы или ключевого слова (NFKC, нижний регистр, схлопывание пробелов).
#[must_use]
pub fn normalize_phrase(input: &str) -> String {
    let normalized: String = input.nfkc().collect();
    normalized
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Разбивает фразу на нормализованные словесные токены для поиска ключевых слов.
#[must_use]
pub(crate) fn tokenize_for_matching(input: &str) -> Vec<String> {
    let normalized: String = input
        .nfkc()
        .collect::<String>()
        .to_lowercase()
        .replace('ё', "е");
    normalized
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Проверяет, содержит ли произнесённая фраза или предложение указанное ключевое слово
/// (по границам слов, без учёта регистра и знаков препинания).
#[must_use]
pub fn contains_keyword(phrase: &str, keyword: &str) -> bool {
    let phrase_tokens = tokenize_for_matching(phrase);
    let keyword_tokens = tokenize_for_matching(keyword);
    if keyword_tokens.is_empty() || phrase_tokens.len() < keyword_tokens.len() {
        return false;
    }
    phrase_tokens
        .windows(keyword_tokens.len())
        .any(|window| window == keyword_tokens.as_slice())
}

/// Фраза активации голосовой команды.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerPhrase {
    pub text: String,
    pub language: Option<Locale>,
}

impl TriggerPhrase {
    #[must_use]
    pub fn new(text: impl AsRef<str>, language: Option<Locale>) -> Self {
        Self {
            text: normalize_phrase(text.as_ref()),
            language,
        }
    }

    #[must_use]
    pub fn normalized_text(&self) -> String {
        normalize_phrase(&self.text)
    }
}

/// Описание целевого приложения.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppTarget {
    /// Платформенный идентификатор (имя процесса / `.desktop` ID на Linux / package name на Android).
    pub identifier: String,
    /// Человекочитаемое имя приложения.
    pub display_name: String,
}

impl AppTarget {
    #[must_use]
    pub fn new(identifier: impl Into<String>, display_name: impl Into<String>) -> Self {
        Self {
            identifier: identifier.into(),
            display_name: display_name.into(),
        }
    }
}

/// Виды системных действий (Этап 1 / MVP).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SystemActionKind {
    VolumeUp,
    VolumeDown,
    VolumeMute,
    VolumeSet(u8),
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    MediaStop,
    LockScreen,
    ToggleWifi(bool),
    ToggleBluetooth(bool),
    BrightnessUp,
    BrightnessDown,
    Custom(String),
}

/// Модификаторы горячих клавиш (архитектурный задел).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HotkeyModifier {
    Ctrl,
    Alt,
    Shift,
    Super,
}

/// Расширяемое перечисление действий голосовой команды.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommandAction {
    /// Запуск приложения (Этап 1 / MVP).
    LaunchApp(AppTarget),
    /// Закрытие приложения (Этап 1 / MVP).
    CloseApp(AppTarget),
    /// Системное действие (Этап 1 / MVP).
    SystemAction(SystemActionKind),
    /// Выполнение shell-скрипта (архитектурный задел).
    RunShellScript {
        script: String,
        args: Vec<String>,
        working_dir: Option<PathBuf>,
    },
    /// Эмуляция горячих клавиш (архитектурный задел).
    SendHotkey {
        modifiers: Vec<HotkeyModifier>,
        key: String,
    },
}

impl CommandAction {
    /// Возвращает целевое приложение, если действие затрагивает приложение.
    #[must_use]
    pub fn app_target(&self) -> Option<&AppTarget> {
        match self {
            Self::LaunchApp(target) | Self::CloseApp(target) => Some(target),
            Self::SystemAction(_)
            | Self::RunShellScript { .. }
            | Self::SendHotkey { .. } => None,
        }
    }
}

/// Пользовательская голосовая команда.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceCommand {
    pub id: CommandId,
    pub name: String,
    /// Флаг активности (отключённые команды сохраняются, но исключаются из STT-грамматики и сопоставления).
    pub enabled: bool,
    pub triggers: Vec<TriggerPhrase>,
    pub action: CommandAction,
    pub response_text: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl VoiceCommand {
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        triggers: Vec<TriggerPhrase>,
        action: CommandAction,
        response_text: Option<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: CommandId::new(),
            name: name.into(),
            enabled: true,
            triggers,
            action,
            response_text,
            created_at: now,
            updated_at: now,
        }
    }
}

/// Контейнер для импорта и экспорта команд.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandBundle {
    pub schema_version: u32,
    pub exported_at: Timestamp,
    pub commands: Vec<VoiceCommand>,
}

impl CommandBundle {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    #[must_use]
    pub fn new(commands: Vec<VoiceCommand>) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            exported_at: Utc::now(),
            commands,
        }
    }
}

/// Ошибка валидации схемы/полей команды при импорте.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportValidationError {
    pub command_index: usize,
    pub command_id: Option<CommandId>,
    pub field: String,
    pub message: String,
}

/// Результат валидации и применения импорта команд.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub imported: Vec<CommandId>,
    pub rejected_invalid: Vec<ImportValidationError>,
    pub blocked_security: Vec<SecurityViolation>,
}

/// Строгая валидация полей голосовой команды (используется при создании, редактировании и импорте).
#[must_use]
pub fn validate_command(command: &VoiceCommand, index: usize) -> Vec<ImportValidationError> {
    let mut errors = Vec::new();

    if command.name.trim().is_empty() {
        errors.push(ImportValidationError {
            command_index: index,
            command_id: Some(command.id),
            field: "name".to_owned(),
            message: "Название команды не может быть пустым".to_owned(),
        });
    }

    if command.triggers.is_empty() {
        errors.push(ImportValidationError {
            command_index: index,
            command_id: Some(command.id),
            field: "triggers".to_owned(),
            message: "Команда должна содержать хотя бы одно ключевое слово".to_owned(),
        });
    } else if command
        .triggers
        .iter()
        .any(|t| t.normalized_text().is_empty())
    {
        errors.push(ImportValidationError {
            command_index: index,
            command_id: Some(command.id),
            field: "triggers".to_owned(),
            message: "Ключевое слово не может быть пустым".to_owned(),
        });
    }

    match &command.action {
        CommandAction::LaunchApp(target) | CommandAction::CloseApp(target) => {
            if target.identifier.trim().is_empty() {
                errors.push(ImportValidationError {
                    command_index: index,
                    command_id: Some(command.id),
                    field: "action.identifier".to_owned(),
                    message: "Идентификатор приложения не может быть пустым".to_owned(),
                });
            }
            if target.display_name.trim().is_empty() {
                errors.push(ImportValidationError {
                    command_index: index,
                    command_id: Some(command.id),
                    field: "action.display_name".to_owned(),
                    message: "Отображаемое имя приложения не может быть пустым".to_owned(),
                });
            }
        }
        CommandAction::SystemAction(SystemActionKind::VolumeSet(level)) if *level > 100 => {
            errors.push(ImportValidationError {
                command_index: index,
                command_id: Some(command.id),
                field: "action.VolumeSet".to_owned(),
                message: "Уровень громкости должен быть в диапазоне 0..=100".to_owned(),
            });
        }
        CommandAction::SystemAction(SystemActionKind::Custom(name)) if name.trim().is_empty() => {
            errors.push(ImportValidationError {
                command_index: index,
                command_id: Some(command.id),
                field: "action.Custom".to_owned(),
                message: "Имя пользовательского системного действия не может быть пустым".to_owned(),
            });
        }
        CommandAction::RunShellScript { script, .. } if script.trim().is_empty() => {
            errors.push(ImportValidationError {
                command_index: index,
                command_id: Some(command.id),
                field: "action.script".to_owned(),
                message: "Путь или тело shell-скрипта не может быть пустым".to_owned(),
            });
        }
        CommandAction::SendHotkey { key, .. } if key.trim().is_empty() => {
            errors.push(ImportValidationError {
                command_index: index,
                command_id: Some(command.id),
                field: "action.key".to_owned(),
                message: "Клавиша для горячей комбинации не может быть пустой".to_owned(),
            });
        }
        CommandAction::SystemAction(_)
        | CommandAction::RunShellScript { .. }
        | CommandAction::SendHotkey { .. } => {}
    }

    errors
}

/// Возвращает стандартный путь к файлу команд в каталоге конфигурации ОС
/// (например, `$XDG_CONFIG_HOME/orpheus/commands.json` или `~/.config/orpheus/commands.json`).
#[must_use]
pub fn default_commands_path() -> Option<PathBuf> {
    ProjectDirs::from("io", "orpheus", "orpheus")
        .map(|dirs| dirs.config_dir().join("commands.json"))
}

/// Сохраняет список голосовых команд в JSON-файл в формате `CommandBundle`.
/// При необходимости создаёт родительские директории.
pub fn save_commands_file(path: &Path, commands: &[VoiceCommand]) -> Result<(), CoreError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let bundle = CommandBundle::new(commands.to_vec());
    let json = serde_json::to_string_pretty(&bundle)?;

    let tmp_path = path.with_extension("json.tmp");
    if fs::write(&tmp_path, &json).is_ok() && fs::rename(&tmp_path, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&tmp_path);
    fs::write(path, json)?;
    Ok(())
}

/// Загружает список голосовых команд из JSON-файла (`CommandBundle`).
pub fn load_commands_file(path: &Path) -> Result<Vec<VoiceCommand>, CoreError> {
    let raw = fs::read_to_string(path)?;
    let bundle: CommandBundle = serde_json::from_str(&raw)?;
    if bundle.schema_version != CommandBundle::CURRENT_SCHEMA_VERSION {
        return Err(CoreError::UnsupportedSchemaVersion(bundle.schema_version));
    }
    Ok(bundle.commands)
}
