use std::collections::HashSet;

use orpheus_core::{
    AppTarget, AssistantState, AudioDevice, AudioDeviceId, AudioDirection, CommandAction,
    CommandId, CoreEvent, CoreInput, CoreSnapshot, LanguageMode, Locale, ModelKind, OrpheusCore,
    ResolvedTheme, SecurityCheckStage, SystemActionKind, ThemeMode, TriggerPhrase, VoiceCommand,
    normalize_phrase,
};
use tokio::sync::broadcast;

use crate::platform::{InstalledDesktopApp, TrayService, discover_desktop_apps};

/// Активный экран десктопного приложения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopScreen {
    Welcome = 0,
    Main = 1,
    Settings = 2,
    CommandEditor = 3,
}

/// Визуальное состояние центральной кнопки активации (по макету `desktop_main_states`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionButtonVisualState {
    Idle = 0,
    Listening = 1,
    Recognizing = 2,
    Executing = 3,
    NotRecognized = 4,
    ExecutionFailed = 5,
    Paused = 6,
}

/// Пункт списка команд для отображения в Slint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRowView {
    pub id: String,
    pub name: String,
    pub action_summary: String,
    pub enabled: bool,
    pub selected: bool,
}

/// Пункт списка ключевых слов в редакторе команды.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeywordRowView {
    pub text: String,
    pub selected: bool,
}

/// Кандидат приложения в редакторе команд (с проверкой `ProtectedAppRegistry` из ядра).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppCandidateView {
    pub identifier: String,
    pub display_name: String,
    pub category: String,
    pub is_protected: bool,
}

/// Системное действие для выбора в редакторе команд.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemActionOption {
    pub key: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub kind: SystemActionKind,
}

/// Проекция `CoreSnapshot` и состояния UI-навигации для Slint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopViewState {
    pub current_screen: DesktopScreen,
    pub is_dark_theme: bool,

    // Welcome
    pub welcome_input_name: String,
    pub welcome_output_name: String,
    pub welcome_other_inputs: Vec<AudioDevice>,
    pub welcome_other_outputs: Vec<AudioDevice>,

    // Main
    pub button_state: ActionButtonVisualState,
    pub is_activation_locked: bool,
    pub status_title: String,
    pub status_subtitle: String,
    pub info_pill_text: String,
    pub security_alert: String,

    // Settings — Interface
    pub theme_mode_index: i32,
    pub autostart_enabled: bool,
    pub minimize_to_tray: bool,
    pub power_adaptation_enabled: bool,
    pub settings_feedback: String,

    // Settings — Audio
    pub input_device_names: Vec<String>,
    pub selected_input_index: i32,
    pub output_device_names: Vec<String>,
    pub selected_output_index: i32,
    pub auto_switch_input: bool,
    pub auto_switch_output: bool,
    pub mic_test_status: String,

    // Settings — Models
    pub language_options: Vec<String>,
    pub selected_language_index: i32,
    pub stt_model_options: Vec<String>,
    pub selected_stt_index: i32,
    pub extra_models_summary: String,
    pub tts_voice_options: Vec<String>,
    pub selected_tts_index: i32,
    pub wake_word_enabled: bool,

    // Settings — Commands
    pub commands: Vec<CommandRowView>,
    pub selected_commands_count: i32,
    pub all_commands_selected: bool,

    // Command Editor
    pub editor_is_editing: bool,
    pub editor_keywords: Vec<KeywordRowView>,
    pub editor_selected_keywords_count: i32,
    pub editor_is_adding_keyword: bool,
    pub editor_validation_error: String,
    pub app_candidates: Vec<AppCandidateView>,
}

/// Тонкий десктопный UI-контроллер на Linux (`DesktopUISlint` из `UML.md`).
/// Не содержит бизнес-логики: отправляет `CoreInput`, принимает `CoreEvent`, рендерит `CoreSnapshot`.
pub struct DesktopUISlint {
    pub tray: TrayService,
    core: OrpheusCore,
    event_rx: broadcast::Receiver<CoreEvent>,
    current_screen: DesktopScreen,
    transient_button_state: Option<(ActionButtonVisualState, String, String, String)>,
    security_alert: String,
    settings_feedback: String,
    mic_test_status: String,
    selected_command_ids: HashSet<CommandId>,
    editing_command_id: Option<CommandId>,
    editor_keywords: Vec<String>,
    selected_keyword_indices: HashSet<usize>,
    editor_is_adding_keyword: bool,
    editor_validation_error: String,
    installed_apps: Vec<InstalledDesktopApp>,
}

impl DesktopUISlint {
    #[must_use]
    pub fn new(core: OrpheusCore) -> Self {
        let event_rx = core.subscribe();
        let installed_apps = discover_desktop_apps();
        let current_screen = if core.is_first_launch() {
            DesktopScreen::Welcome
        } else {
            DesktopScreen::Main
        };
        Self {
            tray: TrayService::new(),
            core,
            event_rx,
            current_screen,
            transient_button_state: None,
            security_alert: String::new(),
            settings_feedback: String::new(),
            mic_test_status: String::new(),
            selected_command_ids: HashSet::new(),
            editing_command_id: None,
            editor_keywords: Vec::new(),
            selected_keyword_indices: HashSet::new(),
            editor_is_adding_keyword: false,
            editor_validation_error: String::new(),
            installed_apps,
        }
    }

    /// Отправляет входное действие в `OrpheusCore` и обрабатывает порождённые события.
    pub fn send_input(&mut self, input: CoreInput) {
        self.core.handle_input(input);
        self.poll_events();
    }

    /// Вычитывает все накопившиеся события `CoreEvent` из ядра.
    pub fn poll_events(&mut self) {
        while let Ok(event) = self.event_rx.try_recv() {
            self.on_event(&event);
        }
    }

    /// Реагирует на исходящее событие ядра `CoreEvent`.
    pub fn on_event(&mut self, event: &CoreEvent) {
        match event {
            CoreEvent::StateChanged { to, .. } => {
                let label = format_state(*to);
                self.tray
                    .update_status(format!("Orpheus — {label}"), *to == AssistantState::Paused);
                if *to != AssistantState::Idle {
                    self.transient_button_state = None;
                }
            }
            CoreEvent::CommandNotRecognized(text) => {
                let subtitle = if text.trim().is_empty() {
                    "Повторите фразу ещё раз".to_owned()
                } else {
                    format!("Не распознано: «{}»", text.trim())
                };
                self.transient_button_state = Some((
                    ActionButtonVisualState::NotRecognized,
                    "Команда не распознана".to_owned(),
                    subtitle,
                    "Не распознано".to_owned(),
                ));
            }
            CoreEvent::CommandExecuted(_) => {
                self.security_alert.clear();
                self.transient_button_state = None;
            }
            CoreEvent::CommandExecutionFailed { reason, .. } => {
                self.transient_button_state = Some((
                    ActionButtonVisualState::ExecutionFailed,
                    "Сбой выполнения программы".to_owned(),
                    reason.clone(),
                    "Сбой".to_owned(),
                ));
            }
            CoreEvent::CommandsUpdated => {
                // Очистить выделение от удалённых команд
                let existing: HashSet<CommandId> =
                    self.core.commands().iter().map(|c| c.id).collect();
                self.selected_command_ids.retain(|id| existing.contains(id));
                self.editor_validation_error.clear();
            }
            CoreEvent::ProtectedAppBlocked(violation) => {
                self.security_alert = violation.message.clone();
                if self.current_screen == DesktopScreen::CommandEditor {
                    self.editor_validation_error = violation.message.clone();
                }
            }
            CoreEvent::SettingsUpdated(_) => {
                self.settings_feedback =
                    "Изменения применены и сохранены локально".to_owned();
            }
            CoreEvent::SettingsExportCompleted(path) => {
                self.settings_feedback = format!("Настройки экспортированы: {}", path.display());
            }
            CoreEvent::SettingsExportFailed(err) => {
                self.settings_feedback = format!("Ошибка экспорта настроек: {err}");
            }
            CoreEvent::SettingsImportCompleted(report) => {
                if report.warnings.is_empty() {
                    self.settings_feedback = "Настройки успешно импортированы".to_owned();
                } else {
                    self.settings_feedback = format!(
                        "Настройки импортированы с предупреждениями ({})",
                        report.warnings.len()
                    );
                }
            }
            CoreEvent::SettingsImportFailed(err) => {
                self.settings_feedback = format!("Ошибка импорта настроек: {err}");
            }
            CoreEvent::ImportCompleted(report) => {
                let rejected = report.rejected_invalid.len() + report.blocked_security.len();
                self.settings_feedback = format!(
                    "Импортировано команд: {}, отклонено: {}",
                    report.imported.len(),
                    rejected
                );
            }
            CoreEvent::ImportFailed(err) => {
                self.settings_feedback = format!("Ошибка импорта команд: {err}");
            }
            CoreEvent::ExportCompleted(path) => {
                self.settings_feedback = format!("Команды экспортированы: {}", path.display());
            }
            CoreEvent::ExportFailed(err) => {
                self.settings_feedback = format!("Ошибка экспорта команд: {err}");
            }
            CoreEvent::AudioError(err) => {
                self.mic_test_status = format!("Ошибка аудио: {err}");
            }
            _ => {}
        }
    }

    pub fn set_screen(&mut self, screen: DesktopScreen) {
        self.current_screen = screen;
        if screen != DesktopScreen::CommandEditor {
            self.editor_validation_error.clear();
            self.editor_is_adding_keyword = false;
            self.selected_keyword_indices.clear();
        }
    }

    pub fn dismiss_security_alert(&mut self) {
        self.security_alert.clear();
    }

    pub fn set_mic_test_status(&mut self, status: impl Into<String>) {
        self.mic_test_status = status.into();
    }

    pub fn set_settings_feedback(&mut self, msg: impl Into<String>) {
        self.settings_feedback = msg.into();
    }

    pub fn toggle_command_selected(&mut self, id: CommandId) {
        if !self.selected_command_ids.remove(&id) {
            self.selected_command_ids.insert(id);
        }
    }

    pub fn toggle_select_all_commands(&mut self) {
        if self.selected_command_ids.is_empty() {
            self.selected_command_ids = self.core.commands().iter().map(|c| c.id).collect();
        } else {
            self.selected_command_ids.clear();
        }
    }

    pub fn disable_selected_commands(&mut self) {
        let ids: Vec<CommandId> = self.selected_command_ids.iter().copied().collect();
        for id in ids {
            self.send_input(CoreInput::SetCommandEnabled { id, enabled: false });
        }
        self.selected_command_ids.clear();
    }

    pub fn delete_selected_commands(&mut self) {
        let ids: Vec<CommandId> = self.selected_command_ids.iter().copied().collect();
        for id in ids {
            self.send_input(CoreInput::DeleteCommand(id));
        }
        self.selected_command_ids.clear();
    }

    pub fn start_create_command(&mut self) {
        self.editing_command_id = None;
        self.editor_keywords.clear();
        self.selected_keyword_indices.clear();
        self.editor_is_adding_keyword = false;
        self.editor_validation_error.clear();
        self.current_screen = DesktopScreen::CommandEditor;
    }

    pub fn start_edit_command(&mut self, id: CommandId) -> Option<VoiceCommand> {
        let cmd = self.core.commands().iter().find(|c| c.id == id).cloned()?;
        self.editing_command_id = Some(id);
        self.editor_keywords = cmd.triggers.iter().map(|t| t.text.clone()).collect();
        self.selected_keyword_indices.clear();
        self.editor_is_adding_keyword = false;
        self.editor_validation_error.clear();
        self.current_screen = DesktopScreen::CommandEditor;
        Some(cmd)
    }

    pub fn start_add_keyword(&mut self) {
        self.editor_is_adding_keyword = true;
        self.editor_validation_error.clear();
    }

    pub fn save_editor_keyword(&mut self, raw: &str) -> bool {
        let normalized = normalize_phrase(raw);
        self.editor_is_adding_keyword = false;
        if normalized.is_empty() {
            return false;
        }
        if !self.editor_keywords.iter().any(|existing| existing == &normalized) {
            self.editor_keywords.push(normalized);
        }
        self.editor_validation_error.clear();
        true
    }

    pub fn toggle_keyword_selected(&mut self, index: usize) {
        if index >= self.editor_keywords.len() {
            return;
        }
        if !self.selected_keyword_indices.remove(&index) {
            self.selected_keyword_indices.insert(index);
        }
    }

    pub fn delete_selected_keywords(&mut self) {
        if self.selected_keyword_indices.is_empty() {
            return;
        }
        let selected = &self.selected_keyword_indices;
        let mut idx = 0;
        self.editor_keywords.retain(|_| {
            let keep = !selected.contains(&idx);
            idx += 1;
            keep
        });
        self.selected_keyword_indices.clear();
    }

    /// Сохраняет новую или редактируемую команду через `OrpheusCore` (с полной проверкой безопасности в ядре).
    pub fn save_editor_command(
        &mut self,
        name: &str,
        command_type: i32,
        app_action_mode: i32,
        selected_app_index: i32,
        selected_system_action_index: i32,
    ) -> bool {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            self.editor_validation_error = "Введите название команды".to_owned();
            return false;
        }

        if self.editor_keywords.is_empty() {
            self.editor_validation_error = "Добавьте хотя бы одно ключевое слово".to_owned();
            return false;
        }

        let triggers: Vec<TriggerPhrase> = self
            .editor_keywords
            .iter()
            .map(|kw| TriggerPhrase::new(kw, None))
            .collect();

        let action = if command_type == 0 {
            let Some(app) = self.installed_apps.get(selected_app_index as usize) else {
                self.editor_validation_error = "Выберите приложение из списка".to_owned();
                return false;
            };
            let target = AppTarget::new(app.identifier.clone(), app.display_name.clone());
            if app_action_mode == 1 {
                CommandAction::CloseApp(target)
            } else {
                CommandAction::LaunchApp(target)
            }
        } else {
            let actions = builtin_system_actions();
            let Some(opt) = actions.get(selected_system_action_index as usize) else {
                self.editor_validation_error = "Выберите системное действие".to_owned();
                return false;
            };
            CommandAction::SystemAction(opt.kind.clone())
        };

        let before_alert = self.security_alert.clone();
        self.editor_validation_error.clear();

        if let Some(edit_id) = self.editing_command_id {
            if let Some(mut existing) = self
                .core
                .commands()
                .iter()
                .find(|c| c.id == edit_id)
                .cloned()
            {
                existing.name = trimmed_name.to_owned();
                existing.triggers = triggers;
                existing.action = action;
                self.send_input(CoreInput::UpdateCommand(existing));
            }
        } else {
            let cmd = VoiceCommand::new(trimmed_name, triggers, action, None);
            self.send_input(CoreInput::CreateCommand(cmd));
        }

        // Если ядро заблокировало защищённое приложение, остаёмся в редакторе с ошибкой
        if !self.editor_validation_error.is_empty()
            || (!self.security_alert.is_empty() && self.security_alert != before_alert)
        {
            return false;
        }

        self.editing_command_id = None;
        self.editor_keywords.clear();
        self.selected_keyword_indices.clear();
        self.editor_is_adding_keyword = false;
        self.current_screen = DesktopScreen::Settings;
        true
    }

    pub fn notify_protected_app_clicked(&mut self, display_name: &str) {
        self.editor_validation_error = format!(
            "Приложение «{display_name}» защищено политикой безопасности и не может использоваться в голосовых командах."
        );
    }

    #[must_use]
    pub fn input_devices(&self) -> Vec<AudioDevice> {
        self.core
            .audio_devices()
            .iter()
            .filter(|d| d.direction == AudioDirection::Input)
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn output_devices(&self) -> Vec<AudioDevice> {
        self.core
            .audio_devices()
            .iter()
            .filter(|d| d.direction == AudioDirection::Output)
            .cloned()
            .collect()
    }

    #[must_use]
    pub fn installed_apps(&self) -> &[InstalledDesktopApp] {
        &self.installed_apps
    }

    /// Возвращает актуальный `CoreSnapshot` из ядра.
    #[must_use]
    pub fn snapshot(&self) -> CoreSnapshot {
        self.core.snapshot()
    }

    /// Формирует полное состояние отображения для Slint на основе `CoreSnapshot`.
    #[must_use]
    pub fn render(&self, snapshot: &CoreSnapshot) -> DesktopViewState {
        let is_dark_theme = match snapshot.settings.appearance.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => self.core.resolved_theme() == ResolvedTheme::Dark,
        };

        let inputs = self.input_devices();
        let outputs = self.output_devices();

        let (welcome_input_name, welcome_other_inputs) =
            split_active_device(&inputs, snapshot.active_input_device.as_ref(), "Встроенный микрофон (системный)");
        let (welcome_output_name, welcome_other_outputs) =
            split_active_device(&outputs, snapshot.active_output_device.as_ref(), "Динамики (системные)");

        let mut input_device_names = vec!["По умолчанию (системное)".to_owned()];
        input_device_names.extend(inputs.iter().map(|d| d.name.clone()));
        let selected_input_index = snapshot
            .active_input_device
            .as_ref()
            .and_then(|id| inputs.iter().position(|d| &d.id == id))
            .map_or(0, |idx| (idx + 1) as i32);

        let mut output_device_names = vec!["По умолчанию (системное)".to_owned()];
        output_device_names.extend(outputs.iter().map(|d| d.name.clone()));
        let selected_output_index = snapshot
            .active_output_device
            .as_ref()
            .and_then(|id| outputs.iter().position(|d| &d.id == id))
            .map_or(0, |idx| (idx + 1) as i32);

        let (button_state, status_title, status_subtitle, info_pill_text) =
            self.compute_main_button_view(snapshot);

        let theme_mode_index = match snapshot.settings.appearance.theme {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        };

        let language_options = vec![
            format!("Как в системе ({})", self.core.system_locale().0),
            "Русский (ru-RU)".to_owned(),
            "English (en-US)".to_owned(),
        ];
        let selected_language_index = match &snapshot.settings.language.mode {
            LanguageMode::SystemDefault => 0,
            LanguageMode::Manual(Locale(code)) if code.to_lowercase().starts_with("en") => 2,
            LanguageMode::Manual(_) => 1,
        };

        let stt_models: Vec<_> = self
            .core
            .models()
            .iter()
            .filter(|m| m.kind == ModelKind::Stt)
            .collect();
        let stt_model_options = if stt_models.is_empty() {
            vec!["Vosk Small RU v0.22 · 45 МБ (локально)".to_owned()]
        } else {
            stt_models
                .iter()
                .map(|m| {
                    let mb = (m.size_bytes / (1024 * 1024)).max(1);
                    format!("{} · {mb} МБ (локально)", m.id.0)
                })
                .collect()
        };
        let extra_models_summary = if stt_models.len() > 1 {
            format!("Дополнительные языковые модели: +{}", stt_models.len() - 1)
        } else {
            "Дополнительные языковые модели: не добавлены".to_owned()
        };

        let tts_voice_options = if self.core.voice_profiles().is_empty() {
            vec!["Ирина · Локальный (нейтральный)".to_owned()]
        } else {
            self.core
                .voice_profiles()
                .iter()
                .map(|p| format!("{} · {}", p.name, p.language.0))
                .collect()
        };

        let commands: Vec<CommandRowView> = self
            .core
            .commands()
            .iter()
            .map(|cmd| {
                let keywords: Vec<&str> = cmd.triggers.iter().map(|t| t.text.as_str()).collect();
                let mut summary = format_action_summary(&cmd.action);
                if !keywords.is_empty() {
                    summary.push_str(" · ");
                    summary.push_str(&keywords.join(", "));
                }
                if !cmd.enabled {
                    summary.push_str(" · отключена");
                }
                CommandRowView {
                    id: cmd.id.to_string(),
                    name: cmd.name.clone(),
                    action_summary: summary,
                    enabled: cmd.enabled,
                    selected: self.selected_command_ids.contains(&cmd.id),
                }
            })
            .collect();

        let editor_keywords: Vec<KeywordRowView> = self
            .editor_keywords
            .iter()
            .enumerate()
            .map(|(idx, text)| KeywordRowView {
                text: text.clone(),
                selected: self.selected_keyword_indices.contains(&idx),
            })
            .collect();
        let editor_selected_keywords_count = self.selected_keyword_indices.len() as i32;

        let selected_commands_count = self.selected_command_ids.len() as i32;
        let all_commands_selected =
            !commands.is_empty() && self.selected_command_ids.len() == commands.len();

        let app_candidates = self
            .installed_apps
            .iter()
            .map(|app| {
                let target = AppTarget::new(app.identifier.clone(), app.display_name.clone());
                let is_protected = self
                    .core
                    .protected_apps()
                    .check_target(&target, SecurityCheckStage::Create)
                    .is_some();
                AppCandidateView {
                    identifier: app.identifier.clone(),
                    display_name: app.display_name.clone(),
                    category: app.category.clone(),
                    is_protected,
                }
            })
            .collect();

        DesktopViewState {
            current_screen: self.current_screen,
            is_dark_theme,
            welcome_input_name,
            welcome_output_name,
            welcome_other_inputs,
            welcome_other_outputs,
            button_state,
            is_activation_locked: snapshot.is_activation_locked,
            status_title,
            status_subtitle,
            info_pill_text,
            security_alert: self.security_alert.clone(),
            theme_mode_index,
            autostart_enabled: snapshot.settings.background.autostart,
            minimize_to_tray: snapshot.settings.background.minimize_to_tray_or_background,
            power_adaptation_enabled: !snapshot.settings.power.disable_power_optimization,
            settings_feedback: self.settings_feedback.clone(),
            input_device_names,
            selected_input_index,
            output_device_names,
            selected_output_index,
            auto_switch_input: snapshot.settings.audio.auto_switch_input_on_headset,
            auto_switch_output: snapshot.settings.audio.auto_switch_output_on_headset,
            mic_test_status: self.mic_test_status.clone(),
            language_options,
            selected_language_index,
            stt_model_options,
            selected_stt_index: 0,
            extra_models_summary,
            tts_voice_options,
            selected_tts_index: 0,
            wake_word_enabled: snapshot.settings.activation.wake_word_enabled,
            commands,
            selected_commands_count,
            all_commands_selected,
            editor_is_editing: self.editing_command_id.is_some(),
            editor_keywords,
            editor_selected_keywords_count,
            editor_is_adding_keyword: self.editor_is_adding_keyword,
            editor_validation_error: self.editor_validation_error.clone(),
            app_candidates,
        }
    }

    fn compute_main_button_view(
        &self,
        snapshot: &CoreSnapshot,
    ) -> (ActionButtonVisualState, String, String, String) {
        if snapshot.state == AssistantState::Idle
            && let Some((state, title, subtitle, pill)) = &self.transient_button_state
        {
            return (*state, title.clone(), subtitle.clone(), pill.clone());
        }

        let wake_label = if snapshot.settings.activation.wake_word_enabled {
            "Ключевое слово вкл."
        } else {
            "Ключевое слово выкл."
        };

        match snapshot.state {
            AssistantState::Idle => (
                ActionButtonVisualState::Idle,
                "Ожидание команды".to_owned(),
                "Нажмите или скажите «Орфей»".to_owned(),
                format!("Микрофон активен · {wake_label}"),
            ),
            AssistantState::Paused => (
                ActionButtonVisualState::Paused,
                "Прослушивание на паузе".to_owned(),
                "Нажмите кнопку для ручной активации".to_owned(),
                "Фоновое прослушивание приостановлено".to_owned(),
            ),
            AssistantState::Listening => (
                ActionButtonVisualState::Listening,
                "Слушаю команду...".to_owned(),
                "Говорите чётко · кнопка заблокирована".to_owned(),
                "Запись".to_owned(),
            ),
            AssistantState::Recognizing => (
                ActionButtonVisualState::Recognizing,
                "Определение команды...".to_owned(),
                "Локальный анализ речи".to_owned(),
                "Анализ".to_owned(),
            ),
            AssistantState::Executing | AssistantState::Speaking => (
                ActionButtonVisualState::Executing,
                "Выполнение программы...".to_owned(),
                "Обработка команды".to_owned(),
                "Выполнение".to_owned(),
            ),
        }
    }
}

/// Список системных действий для редактора команд (Этап 1 / MVP).
#[must_use]
pub fn builtin_system_actions() -> Vec<SystemActionOption> {
    vec![
        SystemActionOption {
            key: "volume_mute",
            title: "Выключить звук",
            subtitle: "Переключить беззвучный режим (Mute)",
            kind: SystemActionKind::VolumeMute,
        },
        SystemActionOption {
            key: "volume_up",
            title: "Увеличить громкость",
            subtitle: "Повысить системную громкость",
            kind: SystemActionKind::VolumeUp,
        },
        SystemActionOption {
            key: "volume_down",
            title: "Уменьшить громкость",
            subtitle: "Понизить системную громкость",
            kind: SystemActionKind::VolumeDown,
        },
        SystemActionOption {
            key: "lock_screen",
            title: "Блокировка экрана",
            subtitle: "Заблокировать текущую сессию",
            kind: SystemActionKind::LockScreen,
        },
        SystemActionOption {
            key: "media_play_pause",
            title: "Пауза / воспроизведение медиа",
            subtitle: "Переключить воспроизведение плеера",
            kind: SystemActionKind::MediaPlayPause,
        },
        SystemActionOption {
            key: "brightness_up",
            title: "Увеличить яркость",
            subtitle: "Повысить яркость экрана на 10%",
            kind: SystemActionKind::BrightnessUp,
        },
        SystemActionOption {
            key: "brightness_down",
            title: "Уменьшить яркость",
            subtitle: "Понизить яркость экрана на 10%",
            kind: SystemActionKind::BrightnessDown,
        },
    ]
}

fn split_active_device(
    devices: &[AudioDevice],
    active_id: Option<&AudioDeviceId>,
    fallback_name: &str,
) -> (String, Vec<AudioDevice>) {
    if devices.is_empty() {
        return (fallback_name.to_owned(), Vec::new());
    }
    let active_idx = active_id
        .and_then(|id| devices.iter().position(|d| &d.id == id))
        .or_else(|| devices.iter().position(|d| d.is_system_default))
        .unwrap_or(0);
    let current_name = devices[active_idx].name.clone();
    let others = devices
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != active_idx)
        .map(|(_, d)| d.clone())
        .collect();
    (current_name, others)
}

fn format_action_summary(action: &CommandAction) -> String {
    match action {
        CommandAction::LaunchApp(target) => format!("Запуск: {}", target.display_name),
        CommandAction::CloseApp(target) => format!("Закрыть: {}", target.display_name),
        CommandAction::SystemAction(kind) => format!("Системное действие · {}", format_sys_kind(kind)),
        CommandAction::RunShellScript { script, .. } => format!("Скрипт: {script}"),
        CommandAction::SendHotkey { key, .. } => format!("Горячая клавиша: {key}"),
    }
}

fn format_sys_kind(kind: &SystemActionKind) -> &'static str {
    match kind {
        SystemActionKind::VolumeMute => "Mute",
        SystemActionKind::VolumeUp => "Громкость +",
        SystemActionKind::VolumeDown => "Громкость -",
        SystemActionKind::VolumeSet(_) => "Громкость",
        SystemActionKind::MediaPlayPause => "Медиа: Пауза",
        SystemActionKind::MediaNext => "Следующий трек",
        SystemActionKind::MediaPrevious => "Предыдущий трек",
        SystemActionKind::MediaStop => "Стоп медиа",
        SystemActionKind::LockScreen => "Блокировка экрана",
        SystemActionKind::ToggleWifi(_) => "Wi-Fi",
        SystemActionKind::ToggleBluetooth(_) => "Bluetooth",
        SystemActionKind::BrightnessUp => "Яркость +",
        SystemActionKind::BrightnessDown => "Яркость -",
        SystemActionKind::Custom(_) => "Пользовательское",
    }
}

fn format_state(state: AssistantState) -> &'static str {
    match state {
        AssistantState::Idle => "Ожидание",
        AssistantState::Paused => "Пауза",
        AssistantState::Listening => "Прослушивание",
        AssistantState::Recognizing => "Распознавание",
        AssistantState::Executing => "Выполнение",
        AssistantState::Speaking => "Ответ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orpheus_core::{AppTarget, CommandAction, OrpheusCore};

    #[test]
    fn activation_locks_button_and_updates_visual_state() {
        let mut ui = DesktopUISlint::new(OrpheusCore::with_defaults());
        ui.set_screen(DesktopScreen::Main);

        let before = ui.render(&ui.snapshot());
        assert_eq!(before.button_state, ActionButtonVisualState::Idle);
        assert!(!before.is_activation_locked);

        ui.send_input(CoreInput::ActivateManually);
        let during = ui.render(&ui.snapshot());
        assert_eq!(during.button_state, ActionButtonVisualState::Recognizing);
        assert!(during.is_activation_locked);
    }

    #[test]
    fn protected_app_command_is_rejected_by_core_in_editor() {
        let mut ui = DesktopUISlint::new(OrpheusCore::with_defaults());
        ui.installed_apps = vec![InstalledDesktopApp {
            identifier: "org.keepassxc.KeePassXC.desktop".to_owned(),
            display_name: "KeePassXC".to_owned(),
            category: "Менеджер паролей".to_owned(),
        }];
        ui.start_create_command();
        ui.start_add_keyword();
        assert!(ui.save_editor_keyword("открой пароли"));

        let saved = ui.save_editor_command("Менеджер паролей", 0, 0, 0, 0);
        assert!(!saved);

        let view = ui.render(&ui.snapshot());
        assert_eq!(view.current_screen, DesktopScreen::CommandEditor);
        assert!(!view.editor_validation_error.is_empty());
        assert!(view.commands.is_empty());
    }

    #[test]
    fn theme_and_command_bulk_actions_delegate_to_core() {
        let mut ui = DesktopUISlint::new(OrpheusCore::with_defaults());
        ui.send_input(CoreInput::SetTheme(ThemeMode::Light));
        let view_light = ui.render(&ui.snapshot());
        assert!(!view_light.is_dark_theme);
        assert_eq!(view_light.theme_mode_index, 1);

        let cmd = VoiceCommand::new(
            "Открой браузер",
            vec![TriggerPhrase::new("открой браузер", None)],
            CommandAction::LaunchApp(AppTarget::new("firefox.desktop", "Firefox")),
            None,
        );
        ui.send_input(CoreInput::CreateCommand(cmd));
        assert_eq!(ui.render(&ui.snapshot()).commands.len(), 1);

        ui.toggle_select_all_commands();
        assert_eq!(ui.render(&ui.snapshot()).selected_commands_count, 1);

        ui.disable_selected_commands();
        let after_disable = ui.render(&ui.snapshot());
        assert!(!after_disable.commands[0].enabled);

        ui.toggle_select_all_commands();
        ui.delete_selected_commands();
        assert!(ui.render(&ui.snapshot()).commands.is_empty());
    }

    #[test]
    fn skips_welcome_screen_when_settings_file_already_exists() {
        let base = std::env::temp_dir().join(format!("orpheus_ui_first_launch_{}", std::process::id()));
        let settings_path = base.join("settings.json");
        let _ = std::fs::remove_dir_all(&base);

        // Первый запуск -> экран приветствия
        let first_core = OrpheusCore::with_defaults().with_settings_path(settings_path.clone());
        let first_ui = DesktopUISlint::new(first_core);
        assert_eq!(first_ui.render(&first_ui.snapshot()).current_screen, DesktopScreen::Welcome);

        // Повторный запуск -> сразу главный экран
        let second_core = OrpheusCore::with_defaults().with_settings_path(settings_path);
        let second_ui = DesktopUISlint::new(second_core);
        assert_eq!(second_ui.render(&second_ui.snapshot()).current_screen, DesktopScreen::Main);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn command_editor_separates_name_and_keywords_with_add_select_delete_flow() {
        let mut ui = DesktopUISlint::new(OrpheusCore::with_defaults());
        ui.installed_apps = vec![InstalledDesktopApp {
            identifier: "firefox.desktop".to_owned(),
            display_name: "Firefox".to_owned(),
            category: "Браузер".to_owned(),
        }];

        ui.start_create_command();
        let initial = ui.render(&ui.snapshot());
        assert!(!initial.editor_is_adding_keyword);
        assert!(initial.editor_keywords.is_empty());

        // Нельзя сохранить команду без ключевых слов
        assert!(!ui.save_editor_command("Запуск браузера", 0, 0, 0, 0));
        assert!(!ui.render(&ui.snapshot()).editor_validation_error.is_empty());

        // Нажатие «Добавить ключевое слово» открывает поле ввода
        ui.start_add_keyword();
        assert!(ui.render(&ui.snapshot()).editor_is_adding_keyword);

        // После сохранения поле ввода скрывается, а слово появляется в списке
        assert!(ui.save_editor_keyword("  Браузер "));
        let after_first = ui.render(&ui.snapshot());
        assert!(!after_first.editor_is_adding_keyword);
        assert_eq!(after_first.editor_keywords.len(), 1);
        assert_eq!(after_first.editor_keywords[0].text, "браузер");

        // Добавляем ещё два ключевых слова
        ui.start_add_keyword();
        assert!(ui.save_editor_keyword("интернет"));
        ui.start_add_keyword();
        assert!(ui.save_editor_keyword("лиса"));
        assert_eq!(ui.render(&ui.snapshot()).editor_keywords.len(), 3);

        // Выделяем одно ключевое слово и удаляем его
        ui.toggle_keyword_selected(1);
        let selected_view = ui.render(&ui.snapshot());
        assert_eq!(selected_view.editor_selected_keywords_count, 1);
        assert!(selected_view.editor_keywords[1].selected);

        ui.delete_selected_keywords();
        let after_delete = ui.render(&ui.snapshot());
        assert_eq!(after_delete.editor_selected_keywords_count, 0);
        assert_eq!(after_delete.editor_keywords.len(), 2);
        assert_eq!(after_delete.editor_keywords[0].text, "браузер");
        assert_eq!(after_delete.editor_keywords[1].text, "лиса");

        // Сохраняем команду с отдельным названием и списком ключевых слов
        assert!(ui.save_editor_command("Запуск браузера", 0, 0, 0, 0));
        let saved_view = ui.render(&ui.snapshot());
        assert_eq!(saved_view.current_screen, DesktopScreen::Settings);
        assert_eq!(saved_view.commands.len(), 1);
        assert_eq!(saved_view.commands[0].name, "Запуск браузера");
        assert!(saved_view.commands[0].action_summary.contains("браузер, лиса"));

        // Редактирование команды восстанавливает её ключевые слова
        let cmd_id: CommandId = saved_view.commands[0].id.parse().expect("valid id");
        let edited = ui.start_edit_command(cmd_id).expect("command exists");
        assert_eq!(edited.name, "Запуск браузера");
        let edit_view = ui.render(&ui.snapshot());
        assert!(edit_view.editor_is_editing);
        assert_eq!(edit_view.editor_keywords.len(), 2);
    }
}
