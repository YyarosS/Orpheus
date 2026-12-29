use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use tokio::sync::broadcast;
use tracing::warn;

use crate::audio::{
    AudioDevice, AudioDeviceKind, AudioDirection, AudioRouteChangeReason, ModelStatus, VoiceModel,
    VoiceProfile,
};
use crate::commands::{
    CommandBundle, ImportReport, TriggerPhrase, VoiceCommand, load_commands_file, normalize_phrase,
    save_commands_file, tokenize_for_matching, validate_command,
};
use crate::contract::{CoreEvent, CoreInput};
use crate::engines::{
    AudioBackend, NoopAudioBackend, NoopSystemActionExecutor, NoopTtsEngine, NoopWakeWordEngine,
    SttEngine, SystemActionExecutor, TtsEngine, VoskSttEngine, WakeWordEngine,
};
use crate::security::{ProtectedAppRegistry, SecurityCheckStage};
use crate::settings::{
    AppSettings, PowerAdaptationPolicy, PowerState, ResolvedTheme, SettingsBundle,
    SettingsImportReport, SettingsImportWarning, VisibilityState, load_settings_file,
    save_settings_file,
};
use crate::state::{AssistantState, CoreSnapshot};
use crate::types::{AudioDeviceId, AudioFrame, CommandId, Locale, ModelId};

const EVENT_CHANNEL_CAPACITY: usize = 256;

/// Фасадный контейнер ядра `orpheus-core`: объединяет машину состояний,
/// реестр безопасности, команды, настройки и подключаемые подсистемы.
pub struct OrpheusCore {
    state: AssistantState,
    commands: Vec<VoiceCommand>,
    commands_path: Option<PathBuf>,
    settings: AppSettings,
    settings_path: Option<PathBuf>,
    is_first_launch: bool,
    protected_apps: ProtectedAppRegistry,
    power_state: PowerState,
    active_input_device: Option<AudioDeviceId>,
    active_output_device: Option<AudioDeviceId>,
    audio_devices: Vec<AudioDevice>,
    models: Vec<VoiceModel>,
    voice_profiles: Vec<VoiceProfile>,
    resolved_theme: ResolvedTheme,
    visibility: VisibilityState,
    system_locale: Locale,
    wake_word: Box<dyn WakeWordEngine>,
    stt: Box<dyn SttEngine>,
    tts: Box<dyn TtsEngine>,
    audio: Box<dyn AudioBackend>,
    executor: Box<dyn SystemActionExecutor>,
    event_tx: broadcast::Sender<CoreEvent>,
}

impl OrpheusCore {
    /// Создаёт экземпляр ядра с внедрёнными реализациями трейтов подсистем.
    #[must_use]
    pub fn new(
        wake_word: Box<dyn WakeWordEngine>,
        stt: Box<dyn SttEngine>,
        tts: Box<dyn TtsEngine>,
        audio: Box<dyn AudioBackend>,
        executor: Box<dyn SystemActionExecutor>,
    ) -> Self {
        let (event_tx, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let audio_devices = audio.list_devices();

        Self {
            state: AssistantState::Idle,
            commands: Vec::new(),
            commands_path: None,
            settings: AppSettings::default(),
            settings_path: None,
            is_first_launch: true,
            protected_apps: ProtectedAppRegistry::with_builtin_defaults(),
            power_state: PowerState::AcPower,
            active_input_device: None,
            active_output_device: None,
            audio_devices,
            models: Vec::new(),
            voice_profiles: Vec::new(),
            resolved_theme: ResolvedTheme::default(),
            visibility: VisibilityState::default(),
            system_locale: Locale::system_default(),
            wake_word,
            stt,
            tts,
            audio,
            executor,
            event_tx,
        }
    }

    /// Создаёт экземпляр ядра со встроенными безопасными адаптерами по умолчанию.
    #[must_use]
    pub fn with_defaults() -> Self {
        Self::new(
            Box::new(NoopWakeWordEngine::default()),
            Box::new(VoskSttEngine::new(Vec::new())),
            Box::new(NoopTtsEngine::default()),
            Box::new(NoopAudioBackend::default()),
            Box::new(NoopSystemActionExecutor),
        )
    }

    /// Подключает файл постоянного хранения настроек и определяет, является ли запуск первым.
    ///
    /// - Если файл настроек отсутствует — это первый запуск (`is_first_launch() == true`):
    ///   файл сразу создаётся с параметрами по умолчанию.
    /// - Если файл настроек существует — это повторный запуск (`is_first_launch() == false`):
    ///   параметры загружаются из файла и применяются к ядру.
    #[must_use]
    pub fn with_settings_path(mut self, path: PathBuf) -> Self {
        self.load_or_init_settings(path);
        self
    }

    /// Инициализирует или загружает файл параметров настроек по указанному пути.
    pub fn load_or_init_settings(&mut self, path: PathBuf) {
        self.settings_path = Some(path.clone());
        if path.exists() {
            self.is_first_launch = false;
            match load_settings_file(&path) {
                Ok(loaded) => {
                    self.active_input_device = loaded.audio.input_device_id.clone();
                    self.active_output_device = loaded.audio.output_device_id.clone();
                    self.settings = loaded;
                    if self.settings.background.listening_paused
                        && self.state == AssistantState::Idle
                    {
                        self.state = AssistantState::Paused;
                    }
                    self.sync_wake_word_engine();
                    self.apply_power_policy();
                }
                Err(err) => {
                    warn!(
                        "Не удалось загрузить файл настроек {}: {err}. Используются значения по умолчанию.",
                        path.display()
                    );
                    self.persist_settings();
                }
            }
        } else {
            self.is_first_launch = true;
            self.persist_settings();
        }
    }

    /// Возвращает `true`, если программа запущена впервые (файл настроек не существовал до запуска).
    #[must_use]
    pub const fn is_first_launch(&self) -> bool {
        self.is_first_launch
    }

    /// Возвращает путь к файлу настроек, если постоянное хранение подключено.
    #[must_use]
    pub fn settings_path(&self) -> Option<&Path> {
        self.settings_path.as_deref()
    }

    /// Подключает файл постоянного хранения голосовых команд и загружает их при наличии.
    #[must_use]
    pub fn with_commands_path(mut self, path: PathBuf) -> Self {
        self.load_or_init_commands(path);
        self
    }

    /// Инициализирует или загружает файл голосовых команд по указанному пути.
    ///
    /// Каждая загружаемая команда проходит валидацию схемы и проверку `ProtectedAppRegistry`.
    pub fn load_or_init_commands(&mut self, path: PathBuf) {
        self.commands_path = Some(path.clone());
        if path.exists() {
            match load_commands_file(&path) {
                Ok(loaded) => {
                    let mut valid_commands: Vec<VoiceCommand> = Vec::with_capacity(loaded.len());
                    for (index, mut cmd) in loaded.into_iter().enumerate() {
                        if !validate_command(&cmd, index).is_empty() {
                            warn!(
                                "Пропущена некорректная команда (индекс {index}) при загрузке {}",
                                path.display()
                            );
                            continue;
                        }
                        if let Some(violation) = self
                            .protected_apps
                            .check_command(&cmd, SecurityCheckStage::Import)
                        {
                            warn!(
                                "Заблокирована защищённая команда при загрузке {}: {}",
                                path.display(),
                                violation.message
                            );
                            continue;
                        }
                        normalize_command_triggers(&mut cmd);
                        if let Some(existing) = valid_commands.iter_mut().find(|c| c.id == cmd.id) {
                            *existing = cmd;
                        } else {
                            valid_commands.push(cmd);
                        }
                    }
                    self.commands = valid_commands;
                    self.rebuild_stt_grammar();
                }
                Err(err) => {
                    warn!(
                        "Не удалось загрузить файл команд {}: {err}. Используется пустой список команд.",
                        path.display()
                    );
                }
            }
        } else {
            self.persist_commands();
        }
    }

    /// Возвращает путь к файлу команд, если постоянное хранение подключено.
    #[must_use]
    pub fn commands_path(&self) -> Option<&Path> {
        self.commands_path.as_deref()
    }

    /// Подписка UI или внешнего наблюдателя на поток событий `CoreEvent`.
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.event_tx.subscribe()
    }

    /// Публикация исходящего события `CoreEvent` для всех подписчиков.
    pub fn emit(&self, event: CoreEvent) {
        let _ = self.event_tx.send(event);
    }

    /// Возвращает `true`, если кнопка активации заблокирована текущим состоянием.
    #[must_use]
    pub const fn is_activation_locked(&self) -> bool {
        self.state.is_activation_locked()
    }

    /// Возвращает `true`, если адаптация под режим энергопотребления разрешена и активна.
    #[must_use]
    pub const fn power_optimization_active(&self) -> bool {
        !self.settings.power.disable_power_optimization
            && !matches!(self.power_state, PowerState::AcPower)
    }

    /// Возвращает актуальный снимок состояния ядра для тонкого UI.
    #[must_use]
    pub fn snapshot(&self) -> CoreSnapshot {
        CoreSnapshot {
            state: self.state,
            is_activation_locked: self.is_activation_locked(),
            is_first_launch: self.is_first_launch,
            active_input_device: self.active_input_device.clone(),
            active_output_device: self.active_output_device.clone(),
            power_state: self.power_state,
            power_optimization_active: self.power_optimization_active(),
            settings: self.settings.clone(),
        }
    }

    #[must_use]
    pub const fn state(&self) -> AssistantState {
        self.state
    }

    #[must_use]
    pub fn commands(&self) -> &[VoiceCommand] {
        &self.commands
    }

    #[must_use]
    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    #[must_use]
    pub fn protected_apps(&self) -> &ProtectedAppRegistry {
        &self.protected_apps
    }

    pub fn protected_apps_mut(&mut self) -> &mut ProtectedAppRegistry {
        &mut self.protected_apps
    }

    #[must_use]
    pub fn models(&self) -> &[VoiceModel] {
        &self.models
    }

    #[must_use]
    pub fn voice_profiles(&self) -> &[VoiceProfile] {
        &self.voice_profiles
    }

    #[must_use]
    pub fn audio_devices(&self) -> &[AudioDevice] {
        &self.audio_devices
    }

    #[must_use]
    pub const fn resolved_theme(&self) -> ResolvedTheme {
        self.resolved_theme
    }

    #[must_use]
    pub const fn visibility(&self) -> VisibilityState {
        self.visibility
    }

    #[must_use]
    pub fn system_locale(&self) -> &Locale {
        &self.system_locale
    }

    /// Регистрирует локальную модель в ядре и уведомляет подписчиков о её статусе.
    pub fn register_model(&mut self, model: VoiceModel) {
        let model_id = model.id.clone();
        let status = model.status.clone();
        if let Some(existing) = self.models.iter_mut().find(|m| m.id == model_id) {
            *existing = model;
        } else {
            self.models.push(model);
        }
        self.emit(CoreEvent::ModelStatusChanged { model_id, status });
    }

    /// Обновляет статус зарегистрированной модели.
    pub fn update_model_status(&mut self, model_id: &ModelId, status: ModelStatus) {
        if let Some(model) = self.models.iter_mut().find(|m| &m.id == model_id) {
            model.status = status.clone();
            self.emit(CoreEvent::ModelStatusChanged {
                model_id: model_id.clone(),
                status,
            });
        }
    }

    /// Регистрирует голосовой профиль синтеза речи (TTS).
    pub fn register_voice_profile(&mut self, profile: VoiceProfile) {
        if let Some(existing) = self
            .voice_profiles
            .iter_mut()
            .find(|p| p.id == profile.id)
        {
            *existing = profile;
        } else {
            self.voice_profiles.push(profile);
        }
    }

    /// Единая точка обработки всех входящих действий `CoreInput` от UI и ОС.
    pub fn handle_input(&mut self, input: CoreInput) {
        match input {
            // ── Жизненный цикл и прослушивание ──
            CoreInput::ActivateManually => self.handle_activate_manually(),
            CoreInput::PauseListening => self.handle_pause_listening(),
            CoreInput::ResumeListening => self.handle_resume_listening(),

            // ── Управление командами ──
            CoreInput::CreateCommand(cmd) => self.handle_create_command(cmd),
            CoreInput::UpdateCommand(cmd) => self.handle_update_command(cmd),
            CoreInput::DeleteCommand(id) => self.handle_delete_command(id),
            CoreInput::SetCommandEnabled { id, enabled } => {
                self.handle_set_command_enabled(id, enabled);
            }
            CoreInput::ImportCommands(path) => self.handle_import_commands(path),
            CoreInput::ExportCommands(path) => self.handle_export_commands(path),

            // ── Настройки ──
            CoreInput::UpdateSettings(settings) => self.handle_update_settings(settings),
            CoreInput::ResetSettingsToDefaults => self.handle_reset_settings_to_defaults(),
            CoreInput::ImportSettings(path) => self.handle_import_settings(path),
            CoreInput::ExportSettings(path) => self.handle_export_settings(path),
            CoreInput::SelectInputDevice(device_id) => {
                self.settings.audio.input_device_id = device_id.clone();
                self.active_input_device = device_id.clone();
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Input,
                    device_id,
                    reason: AudioRouteChangeReason::ManualSelection,
                });
                self.notify_settings_changed();
            }
            CoreInput::SelectOutputDevice(device_id) => {
                self.settings.audio.output_device_id = device_id.clone();
                self.active_output_device = device_id.clone();
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Output,
                    device_id,
                    reason: AudioRouteChangeReason::ManualSelection,
                });
                self.notify_settings_changed();
            }
            CoreInput::SetAutoSwitchInputOnHeadset(enabled) => {
                self.settings.audio.auto_switch_input_on_headset = enabled;
                self.notify_settings_changed();
            }
            CoreInput::SetAutoSwitchOutputOnHeadset(enabled) => {
                self.settings.audio.auto_switch_output_on_headset = enabled;
                self.notify_settings_changed();
            }
            CoreInput::SelectVoiceProfile(voice_id) => {
                if let Some(profile) = self
                    .voice_profiles
                    .iter()
                    .find(|p| p.id == voice_id)
                    .cloned()
                    && let Err(err) = self.tts.select_voice(&profile)
                {
                    self.emit(CoreEvent::AudioError(err.to_string()));
                }
                self.settings.audio.voice_profile_id = Some(voice_id);
                self.notify_settings_changed();
            }
            CoreInput::SetLanguageMode(mode) => {
                self.settings.language.mode = mode;
                self.notify_settings_changed();
            }
            CoreInput::SetActiveModels(models) => {
                self.settings.language.active_models = models;
                self.notify_settings_changed();
            }
            CoreInput::SetTheme(theme) => {
                self.settings.appearance.theme = theme;
                self.notify_settings_changed();
            }
            CoreInput::UpdateBackgroundSettings(background) => {
                let paused = background.listening_paused;
                self.settings.background = background;
                if paused {
                    self.handle_pause_listening();
                } else if self.state == AssistantState::Paused {
                    self.handle_resume_listening();
                }
                self.notify_settings_changed();
            }
            CoreInput::SetDisablePowerOptimization(disable) => {
                self.settings.power.disable_power_optimization = disable;
                self.apply_power_policy();
                self.notify_settings_changed();
            }
            CoreInput::UpdatePowerSettings(power) => {
                self.settings.power = power;
                self.apply_power_policy();
                self.notify_settings_changed();
            }

            // ── Системные сигналы ОС ──
            CoreInput::AudioDeviceConnected(device) => self.handle_audio_device_connected(device),
            CoreInput::AudioDeviceDisconnected(device_id) => {
                self.handle_audio_device_disconnected(device_id);
            }
            CoreInput::AudioDevicesRefreshed(devices) => {
                self.audio_devices = devices;
                self.emit_audio_devices_updated();
            }
            CoreInput::PowerStateChanged(power_state) => {
                self.power_state = power_state;
                self.apply_power_policy();
            }
            CoreInput::SystemLocaleChanged(locale) => {
                self.system_locale = locale;
            }
            CoreInput::SystemThemeChanged(resolved) => {
                self.resolved_theme = resolved;
            }
            CoreInput::AppVisibilityChanged(visibility) => {
                self.visibility = visibility;
            }
        }
    }

    /// Обрабатывает аудиофрейм в фоновом режиме для активации по ключевому слову (UML 2.1).
    pub fn process_wake_word_frame(&mut self, frame: &AudioFrame) -> bool {
        if self.state != AssistantState::Idle
            || !self.settings.activation.wake_word_enabled
            || self.settings.background.listening_paused
        {
            return false;
        }

        if self.wake_word.process_frame(frame) {
            self.emit(CoreEvent::WakeWordDetected);
            self.begin_listening_and_recognizing();
            true
        } else {
            false
        }
    }

    /// Прогоняет захваченные аудиофреймы через STT, сопоставляет активную команду,
    /// проверяет `ProtectedAppRegistry`, выполняет действие, озвучивает ответ и
    /// гарантированно возвращает машину состояний в `Idle` (UML 2.1).
    pub fn process_speech_frames(&mut self, frames: &[AudioFrame]) {
        if self.state == AssistantState::Listening {
            self.transition_to(AssistantState::Recognizing);
        }
        if self.state != AssistantState::Recognizing {
            return;
        }

        for frame in frames {
            if let Some(partial) = self.stt.accept_audio(frame)
                && !partial.trim().is_empty()
            {
                self.emit(CoreEvent::PartialSpeechRecognized(partial));
            }
        }

        let final_text = self.stt.finalize();
        self.stt.reset();
        if let Err(err) = self.audio.stop_capture() {
            self.emit(CoreEvent::AudioError(err.to_string()));
        }

        self.emit(CoreEvent::FinalSpeechRecognized(final_text.clone()));

        let matched = self.match_active_command(&final_text).cloned();

        match matched {
            None => {
                self.emit(CoreEvent::CommandNotRecognized(final_text));
                self.speak_if_non_empty("Команда не распознана");
            }
            Some(cmd) => {
                self.emit(CoreEvent::CommandMatched(cmd.id));
                self.transition_to(AssistantState::Executing);

                if let Some(violation) = self
                    .protected_apps
                    .check_command(&cmd, SecurityCheckStage::Execute)
                {
                    let message = violation.message.clone();
                    self.emit(CoreEvent::ProtectedAppBlocked(violation));
                    self.speak_if_non_empty(&message);
                } else {
                    match self.executor.execute(&cmd.action) {
                        Ok(()) => {
                            self.emit(CoreEvent::CommandExecuted(cmd.id));
                            if let Some(response) = cmd.response_text.as_deref() {
                                self.speak_if_non_empty(response);
                            }
                        }
                        Err(reason) => {
                            let spoken = format!("Не удалось выполнить команду: {reason}");
                            self.emit(CoreEvent::CommandExecutionFailed {
                                command_id: cmd.id,
                                reason,
                            });
                            self.speak_if_non_empty(&spoken);
                        }
                    }
                }
            }
        }

        // Гарантированный возврат в Idle и разблокировка кнопки активации.
        self.transition_to(AssistantState::Idle);
    }

    /// Пересобирает активную грамматику STT строго по командам с `enabled == true`.
    pub fn rebuild_stt_grammar(&mut self) {
        let phrases: Vec<String> = self
            .commands
            .iter()
            .filter(|cmd| cmd.enabled)
            .flat_map(|cmd| cmd.triggers.iter().map(TriggerPhrase::normalized_text))
            .filter(|phrase| !phrase.is_empty())
            .collect();

        if let Err(err) = self.stt.set_grammar(phrases) {
            self.emit(CoreEvent::AudioError(err.to_string()));
        }
    }

    fn handle_activate_manually(&mut self) {
        if self.is_activation_locked() {
            return;
        }
        self.begin_listening_and_recognizing();
    }

    fn begin_listening_and_recognizing(&mut self) {
        self.transition_to(AssistantState::Listening);

        if let Err(err) = self
            .audio
            .start_capture(self.active_input_device.as_ref())
        {
            self.emit(CoreEvent::AudioError(err.to_string()));
            self.transition_to(AssistantState::Idle);
            return;
        }

        self.transition_to(AssistantState::Recognizing);
    }

    fn handle_pause_listening(&mut self) {
        self.settings.background.listening_paused = true;
        self.persist_settings();
        if let Err(err) = self.wake_word.stop() {
            self.emit(CoreEvent::AudioError(err.to_string()));
        }
        if self.state == AssistantState::Idle {
            self.transition_to(AssistantState::Paused);
        }
    }

    fn handle_resume_listening(&mut self) {
        self.settings.background.listening_paused = false;
        self.persist_settings();
        if self.state == AssistantState::Paused {
            self.transition_to(AssistantState::Idle);
        }
        self.sync_wake_word_engine();
    }

    fn handle_create_command(&mut self, mut cmd: VoiceCommand) {
        if !validate_command(&cmd, 0).is_empty() {
            return;
        }
        if let Some(violation) = self
            .protected_apps
            .check_command(&cmd, SecurityCheckStage::Create)
        {
            self.emit(CoreEvent::ProtectedAppBlocked(violation));
            return;
        }

        normalize_command_triggers(&mut cmd);
        let was_enabled = cmd.enabled;
        self.commands.push(cmd);
        if was_enabled {
            self.rebuild_stt_grammar();
        }
        self.persist_commands();
        self.emit(CoreEvent::CommandsUpdated);
    }

    fn handle_update_command(&mut self, mut cmd: VoiceCommand) {
        if !validate_command(&cmd, 0).is_empty() {
            return;
        }
        if let Some(violation) = self
            .protected_apps
            .check_command(&cmd, SecurityCheckStage::Edit)
        {
            self.emit(CoreEvent::ProtectedAppBlocked(violation));
            return;
        }

        normalize_command_triggers(&mut cmd);
        cmd.updated_at = Utc::now();

        if let Some(existing) = self.commands.iter_mut().find(|c| c.id == cmd.id) {
            *existing = cmd;
            self.rebuild_stt_grammar();
            self.persist_commands();
            self.emit(CoreEvent::CommandsUpdated);
        }
    }

    fn handle_delete_command(&mut self, id: CommandId) {
        let before = self.commands.len();
        self.commands.retain(|cmd| cmd.id != id);
        if self.commands.len() != before {
            self.rebuild_stt_grammar();
            self.persist_commands();
            self.emit(CoreEvent::CommandsUpdated);
        }
    }

    fn handle_set_command_enabled(&mut self, id: CommandId, enabled: bool) {
        if let Some(cmd) = self.commands.iter_mut().find(|c| c.id == id) {
            cmd.enabled = enabled;
            cmd.updated_at = Utc::now();
            self.rebuild_stt_grammar();
            self.persist_commands();
            self.emit(CoreEvent::CommandsUpdated);
        }
    }

    fn handle_import_commands(&mut self, path: PathBuf) {
        let raw = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(err) => {
                self.emit(CoreEvent::ImportFailed(format!(
                    "Не удалось прочитать файл команд: {err}"
                )));
                return;
            }
        };

        let bundle: CommandBundle = match serde_json::from_str(&raw) {
            Ok(parsed) => parsed,
            Err(err) => {
                self.emit(CoreEvent::ImportFailed(format!(
                    "Некорректный формат файла команд: {err}"
                )));
                return;
            }
        };

        if bundle.schema_version != CommandBundle::CURRENT_SCHEMA_VERSION {
            self.emit(CoreEvent::ImportFailed(format!(
                "Неподдерживаемая версия схемы команд: {} (ожидается {})",
                bundle.schema_version,
                CommandBundle::CURRENT_SCHEMA_VERSION
            )));
            return;
        }

        let mut report = ImportReport::default();

        for (index, mut cmd) in bundle.commands.into_iter().enumerate() {
            let validation_errors = validate_command(&cmd, index);
            if !validation_errors.is_empty() {
                report.rejected_invalid.extend(validation_errors);
                continue;
            }

            if let Some(violation) = self
                .protected_apps
                .check_command(&cmd, SecurityCheckStage::Import)
            {
                report.blocked_security.push(violation.clone());
                self.emit(CoreEvent::ProtectedAppBlocked(violation));
                continue;
            }

            normalize_command_triggers(&mut cmd);
            let id = cmd.id;
            if let Some(existing) = self.commands.iter_mut().find(|c| c.id == id) {
                *existing = cmd;
            } else {
                self.commands.push(cmd);
            }
            report.imported.push(id);
        }

        self.rebuild_stt_grammar();
        if !report.imported.is_empty() {
            self.persist_commands();
        }
        self.emit(CoreEvent::ImportCompleted(report));
        self.emit(CoreEvent::CommandsUpdated);
    }

    fn handle_export_commands(&self, path: PathBuf) {
        let bundle = CommandBundle::new(self.commands.clone());
        match serde_json::to_string_pretty(&bundle) {
            Ok(json) => match fs::write(&path, json) {
                Ok(()) => self.emit(CoreEvent::ExportCompleted(path)),
                Err(err) => self.emit(CoreEvent::ExportFailed(format!(
                    "Не удалось записать файл команд: {err}"
                ))),
            },
            Err(err) => self.emit(CoreEvent::ExportFailed(format!(
                "Ошибка сериализации команд: {err}"
            ))),
        }
    }

    fn handle_update_settings(&mut self, mut settings: AppSettings) {
        settings.activation.sensitivity = settings.activation.sensitivity.clamp(0.0, 1.0);
        self.active_input_device = settings.audio.input_device_id.clone();
        self.active_output_device = settings.audio.output_device_id.clone();
        self.settings = settings;
        self.sync_wake_word_engine();
        self.apply_power_policy();
        self.notify_settings_changed();
    }

    fn handle_reset_settings_to_defaults(&mut self) {
        self.settings = AppSettings::default();
        self.active_input_device = None;
        self.active_output_device = None;
        if self.state == AssistantState::Paused {
            self.transition_to(AssistantState::Idle);
        }
        self.sync_wake_word_engine();
        self.apply_power_policy();
        self.notify_settings_changed();
    }

    fn handle_import_settings(&mut self, path: PathBuf) {
        let raw = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(err) => {
                self.emit(CoreEvent::SettingsImportFailed(format!(
                    "Не удалось прочитать файл настроек: {err}"
                )));
                return;
            }
        };

        let bundle: SettingsBundle = match serde_json::from_str(&raw) {
            Ok(parsed) => parsed,
            Err(err) => {
                self.emit(CoreEvent::SettingsImportFailed(format!(
                    "Некорректный формат файла настроек: {err}"
                )));
                return;
            }
        };

        if bundle.schema_version != SettingsBundle::CURRENT_SCHEMA_VERSION {
            self.emit(CoreEvent::SettingsImportFailed(format!(
                "Неподдерживаемая версия схемы настроек: {} (ожидается {})",
                bundle.schema_version,
                SettingsBundle::CURRENT_SCHEMA_VERSION
            )));
            return;
        }

        let mut incoming = bundle.settings;
        let mut warnings = Vec::new();
        let available_devices = self.audio.list_devices();

        // Мягкая адаптация аудиоустройства ввода
        if let Some(input_id) = incoming.audio.input_device_id.clone() {
            let exists = available_devices
                .iter()
                .any(|d| d.direction == AudioDirection::Input && d.id == input_id);
            if !exists {
                incoming.audio.input_device_id = None;
                warnings.push(SettingsImportWarning::MissingInputDeviceFallback {
                    device_id: input_id,
                });
            }
        }

        // Мягкая адаптация аудиоустройства вывода
        if let Some(output_id) = incoming.audio.output_device_id.clone() {
            let exists = available_devices
                .iter()
                .any(|d| d.direction == AudioDirection::Output && d.id == output_id);
            if !exists {
                incoming.audio.output_device_id = None;
                warnings.push(SettingsImportWarning::MissingOutputDeviceFallback {
                    device_id: output_id,
                });
            }
        }

        // Мягкая адаптация списка активных моделей
        let mut retained_models = Vec::with_capacity(incoming.language.active_models.len());
        for model_id in incoming.language.active_models {
            if self.models.iter().any(|m| m.id == model_id) {
                retained_models.push(model_id);
            } else {
                warnings.push(SettingsImportWarning::MissingModelSkipped { model_id });
            }
        }
        incoming.language.active_models = retained_models;

        // Мягкая адаптация голосового профиля
        if let Some(voice_id) = incoming.audio.voice_profile_id.clone()
            && !self.voice_profiles.iter().any(|v| v.id == voice_id)
        {
            incoming.audio.voice_profile_id = None;
            warnings.push(SettingsImportWarning::MissingVoiceProfileFallback { voice_id });
        }

        // Валидация чувствительности Wake Word
        let original_sensitivity = incoming.activation.sensitivity;
        if !(0.0..=1.0).contains(&original_sensitivity) || original_sensitivity.is_nan() {
            let clamped = if original_sensitivity.is_nan() {
                0.5
            } else {
                original_sensitivity.clamp(0.0, 1.0)
            };
            incoming.activation.sensitivity = clamped;
            warnings.push(SettingsImportWarning::InvalidSensitivityClamped {
                original: original_sensitivity,
                clamped,
            });
        }

        self.active_input_device = incoming.audio.input_device_id.clone();
        self.active_output_device = incoming.audio.output_device_id.clone();
        self.settings = incoming;
        self.sync_wake_word_engine();
        self.apply_power_policy();

        let report = SettingsImportReport {
            applied: true,
            warnings,
        };
        self.emit(CoreEvent::SettingsImportCompleted(report));
        self.notify_settings_changed();
    }

    fn handle_export_settings(&self, path: PathBuf) {
        let bundle = SettingsBundle::new(self.settings.clone());
        match serde_json::to_string_pretty(&bundle) {
            Ok(json) => match fs::write(&path, json) {
                Ok(()) => self.emit(CoreEvent::SettingsExportCompleted(path)),
                Err(err) => self.emit(CoreEvent::SettingsExportFailed(format!(
                    "Не удалось записать файл настроек: {err}"
                ))),
            },
            Err(err) => self.emit(CoreEvent::SettingsExportFailed(format!(
                "Ошибка сериализации настроек: {err}"
            ))),
        }
    }

    fn handle_audio_device_connected(&mut self, device: AudioDevice) {
        if let Some(existing) = self
            .audio_devices
            .iter_mut()
            .find(|d| d.id == device.id && d.direction == device.direction)
        {
            *existing = device.clone();
        } else {
            self.audio_devices.push(device.clone());
        }

        self.emit_audio_devices_updated();

        if !device.kind.is_headset_or_headphones() {
            return;
        }

        match device.direction {
            AudioDirection::Input if self.settings.audio.auto_switch_input_on_headset => {
                self.active_input_device = Some(device.id.clone());
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Input,
                    device_id: Some(device.id),
                    reason: AudioRouteChangeReason::HeadsetConnectedAutoSwitch,
                });
            }
            AudioDirection::Output if self.settings.audio.auto_switch_output_on_headset => {
                self.active_output_device = Some(device.id.clone());
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Output,
                    device_id: Some(device.id),
                    reason: AudioRouteChangeReason::HeadsetConnectedAutoSwitch,
                });
            }
            _ => {}
        }
    }

    fn handle_audio_device_disconnected(&mut self, device_id: AudioDeviceId) {
        self.audio_devices.retain(|d| d.id != device_id);
        self.emit_audio_devices_updated();

        if self.active_input_device.as_ref() == Some(&device_id) {
            if self.settings.audio.auto_switch_input_on_headset {
                let builtin = self.find_builtin_device(AudioDirection::Input);
                self.active_input_device = builtin.clone();
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Input,
                    device_id: builtin,
                    reason: AudioRouteChangeReason::HeadsetDisconnectedFallbackToBuiltIn,
                });
            } else {
                let fallback = self.find_default_device(AudioDirection::Input);
                self.active_input_device = fallback.clone();
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Input,
                    device_id: fallback,
                    reason: AudioRouteChangeReason::DeviceUnavailableFallback,
                });
            }
        }

        if self.active_output_device.as_ref() == Some(&device_id) {
            if self.settings.audio.auto_switch_output_on_headset {
                let builtin = self.find_builtin_device(AudioDirection::Output);
                self.active_output_device = builtin.clone();
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Output,
                    device_id: builtin,
                    reason: AudioRouteChangeReason::HeadsetDisconnectedFallbackToBuiltIn,
                });
            } else {
                let fallback = self.find_default_device(AudioDirection::Output);
                self.active_output_device = fallback.clone();
                self.emit(CoreEvent::AudioRouteChanged {
                    direction: AudioDirection::Output,
                    device_id: fallback,
                    reason: AudioRouteChangeReason::DeviceUnavailableFallback,
                });
            }
        }
    }

    fn apply_power_policy(&mut self) {
        if self.settings.power.disable_power_optimization {
            if self.state == AssistantState::Paused && !self.settings.background.listening_paused {
                self.transition_to(AssistantState::Idle);
                self.sync_wake_word_engine();
            }
            self.emit(CoreEvent::PowerProfileApplied {
                power_state: self.power_state,
                optimization_active: false,
            });
            return;
        }

        let policy = match self.power_state {
            PowerState::AcPower => PowerAdaptationPolicy::FullPerformance,
            PowerState::Battery => self.settings.power.battery_policy,
            PowerState::PowerSaver => self.settings.power.power_saver_policy,
        };

        match policy {
            PowerAdaptationPolicy::PauseWakeWord => {
                if let Err(err) = self.wake_word.stop() {
                    self.emit(CoreEvent::AudioError(err.to_string()));
                }
                if self.state == AssistantState::Idle {
                    self.transition_to(AssistantState::Paused);
                }
            }
            PowerAdaptationPolicy::FullPerformance
            | PowerAdaptationPolicy::ReducedWakeWordDutyCycle => {
                if self.state == AssistantState::Paused
                    && !self.settings.background.listening_paused
                {
                    self.transition_to(AssistantState::Idle);
                }
                self.sync_wake_word_engine();
            }
        }

        self.emit(CoreEvent::PowerProfileApplied {
            power_state: self.power_state,
            optimization_active: true,
        });
    }

    fn sync_wake_word_engine(&mut self) {
        let should_run = self.settings.activation.wake_word_enabled
            && !self.settings.background.listening_paused
            && self.state != AssistantState::Paused;

        let result = if should_run {
            self.wake_word.start(
                self.settings.activation.wake_word_phrase.clone(),
                self.settings.activation.sensitivity,
            )
        } else {
            self.wake_word.stop()
        };

        if let Err(err) = result {
            self.emit(CoreEvent::AudioError(err.to_string()));
        }
    }

    /// Ищет активную команду, чьё ключевое слово (или ключевая фраза) встречается
    /// в произнесённом предложении. При нескольких совпадениях выбирается наиболее
    /// длинное (специфичное) ключевое слово.
    fn match_active_command(&self, spoken_text: &str) -> Option<&VoiceCommand> {
        let spoken_tokens = tokenize_for_matching(spoken_text);
        if spoken_tokens.is_empty() {
            return None;
        }

        let mut best_match: Option<(&VoiceCommand, usize, usize)> = None;

        for cmd in self.commands.iter().filter(|c| c.enabled) {
            for trigger in &cmd.triggers {
                let keyword_tokens = tokenize_for_matching(&trigger.text);
                if keyword_tokens.is_empty() || spoken_tokens.len() < keyword_tokens.len() {
                    continue;
                }
                if spoken_tokens
                    .windows(keyword_tokens.len())
                    .any(|window| window == keyword_tokens.as_slice())
                {
                    let word_count = keyword_tokens.len();
                    let char_len: usize = keyword_tokens.iter().map(String::len).sum();
                    let is_better = match best_match {
                        None => true,
                        Some((_, best_words, best_chars)) => {
                            word_count > best_words
                                || (word_count == best_words && char_len > best_chars)
                        }
                    };
                    if is_better {
                        best_match = Some((cmd, word_count, char_len));
                    }
                }
            }
        }

        best_match.map(|(cmd, _, _)| cmd)
    }

    fn speak_if_non_empty(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.transition_to(AssistantState::Speaking);
        match self.tts.synthesize(text) {
            Ok(buffer) => {
                if !buffer.is_empty()
                    && let Err(err) = self
                        .audio
                        .play(self.active_output_device.as_ref(), &buffer)
                {
                    self.emit(CoreEvent::AudioError(err.to_string()));
                }
            }
            Err(err) => self.emit(CoreEvent::AudioError(err.to_string())),
        }
    }

    fn transition_to(&mut self, next: AssistantState) {
        let from = self.state;
        if from == next {
            return;
        }
        self.state = next;
        self.emit(CoreEvent::StateChanged {
            from,
            to: next,
            is_activation_locked: next.is_activation_locked(),
        });
    }

    fn persist_commands(&self) {
        if let Some(path) = &self.commands_path
            && let Err(err) = save_commands_file(path, &self.commands)
        {
            warn!(
                "Не удалось сохранить файл команд {}: {err}",
                path.display()
            );
        }
    }

    fn persist_settings(&self) {
        if let Some(path) = &self.settings_path
            && let Err(err) = save_settings_file(path, &self.settings)
        {
            warn!(
                "Не удалось сохранить файл настроек {}: {err}",
                path.display()
            );
        }
    }

    fn notify_settings_changed(&self) {
        self.persist_settings();
        self.emit(CoreEvent::SettingsUpdated(self.settings.clone()));
    }

    fn emit_audio_devices_updated(&self) {
        let inputs = self
            .audio_devices
            .iter()
            .filter(|d| d.direction == AudioDirection::Input)
            .cloned()
            .collect();
        let outputs = self
            .audio_devices
            .iter()
            .filter(|d| d.direction == AudioDirection::Output)
            .cloned()
            .collect();
        self.emit(CoreEvent::AudioDevicesUpdated { inputs, outputs });
    }

    fn find_builtin_device(&self, direction: AudioDirection) -> Option<AudioDeviceId> {
        self.audio_devices
            .iter()
            .find(|d| d.direction == direction && d.kind == AudioDeviceKind::BuiltIn)
            .map(|d| d.id.clone())
    }

    fn find_default_device(&self, direction: AudioDirection) -> Option<AudioDeviceId> {
        self.audio_devices
            .iter()
            .find(|d| d.direction == direction && d.is_system_default)
            .map(|d| d.id.clone())
    }
}

fn normalize_command_triggers(cmd: &mut VoiceCommand) {
    let mut seen = std::collections::HashSet::new();
    let mut normalized_triggers = Vec::with_capacity(cmd.triggers.len());
    for mut trigger in cmd.triggers.drain(..) {
        trigger.text = normalize_phrase(&trigger.text);
        if !trigger.text.is_empty() && seen.insert(trigger.text.clone()) {
            normalized_triggers.push(trigger);
        }
    }
    cmd.triggers = normalized_triggers;
}
