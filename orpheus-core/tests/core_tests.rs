use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use orpheus_core::{
    AppSettings, AppTarget, AssistantState, AudioBackend, AudioBuffer, AudioDevice,
    AudioDeviceId, AudioDeviceKind, AudioDirection, AudioFrame, AudioRouteChangeReason,
    CommandAction, CommandBundle, CoreError, CoreEvent, CoreInput, HotkeyModifier, Locale,
    ModelId, ModelKind, ModelStatus, OrpheusCore, PowerState, ProtectedAppRegistry,
    ProtectedCategory, SecurityCheckStage, SettingsBundle, SettingsImportWarning, SttEngine,
    SystemActionExecutor, SystemActionKind, ThemeMode, TriggerPhrase, TtsEngine, VoiceCommand,
    VoiceId, VoiceModel, VoiceProfile, WakeWordEngine,
};
use tempfile::tempdir;
use tokio::sync::broadcast;

struct MockWakeWord {
    trigger_next: bool,
    stopped_count: Arc<Mutex<usize>>,
}

impl WakeWordEngine for MockWakeWord {
    fn start(&mut self, _phrase: String, _sensitivity: f32) -> Result<(), CoreError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CoreError> {
        if let Ok(mut guard) = self.stopped_count.lock() {
            *guard += 1;
        }
        Ok(())
    }

    fn process_frame(&mut self, _samples: &AudioFrame) -> bool {
        let hit = self.trigger_next;
        self.trigger_next = false;
        hit
    }
}

struct MockStt {
    partial: Option<String>,
    final_text: String,
    recorded_grammar: Arc<Mutex<Vec<String>>>,
}

impl SttEngine for MockStt {
    fn set_grammar(&mut self, phrases: Vec<String>) -> Result<(), CoreError> {
        if let Ok(mut guard) = self.recorded_grammar.lock() {
            *guard = phrases;
        }
        Ok(())
    }

    fn accept_audio(&mut self, _samples: &AudioFrame) -> Option<String> {
        self.partial.take()
    }

    fn finalize(&mut self) -> String {
        self.final_text.clone()
    }

    fn reset(&mut self) {}
}

struct MockTts {
    spoken: Arc<Mutex<Vec<String>>>,
}

impl TtsEngine for MockTts {
    fn select_voice(&mut self, _profile: &VoiceProfile) -> Result<(), CoreError> {
        Ok(())
    }

    fn synthesize(&mut self, text: &str) -> Result<AudioBuffer, CoreError> {
        if let Ok(mut guard) = self.spoken.lock() {
            guard.push(text.to_owned());
        }
        Ok(AudioBuffer::new(vec![1, 2, 3], 16_000, 1))
    }
}

struct MockAudio {
    devices: Vec<AudioDevice>,
    fail_capture: bool,
}

impl AudioBackend for MockAudio {
    fn list_devices(&self) -> Vec<AudioDevice> {
        self.devices.clone()
    }

    fn start_capture(&mut self, _device_id: Option<&AudioDeviceId>) -> Result<(), CoreError> {
        if self.fail_capture {
            return Err(CoreError::Audio("Микрофон недоступен".to_owned()));
        }
        Ok(())
    }

    fn stop_capture(&mut self) -> Result<(), CoreError> {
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

struct MockExecutor {
    executed: Arc<Mutex<Vec<CommandAction>>>,
    fail_with: Option<String>,
}

impl SystemActionExecutor for MockExecutor {
    fn execute(&self, action: &CommandAction) -> Result<(), String> {
        if let Ok(mut guard) = self.executed.lock() {
            guard.push(action.clone());
        }
        match &self.fail_with {
            Some(err) => Err(err.clone()),
            None => Ok(()),
        }
    }
}

fn drain_events(rx: &mut broadcast::Receiver<CoreEvent>) -> Vec<CoreEvent> {
    let mut events = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        events.push(ev);
    }
    events
}

#[test]
fn state_machine_full_cycle_locks_and_unlocks_activation() {
    let grammar = Arc::new(Mutex::new(Vec::new()));
    let spoken = Arc::new(Mutex::new(Vec::new()));
    let executed = Arc::new(Mutex::new(Vec::new()));
    let stopped = Arc::new(Mutex::new(0));

    let mut core = OrpheusCore::new(
        Box::new(MockWakeWord {
            trigger_next: false,
            stopped_count: Arc::clone(&stopped),
        }),
        Box::new(MockStt {
            partial: Some("открой".to_owned()),
            final_text: "Открой   блокнот".to_owned(),
            recorded_grammar: Arc::clone(&grammar),
        }),
        Box::new(MockTts {
            spoken: Arc::clone(&spoken),
        }),
        Box::new(MockAudio {
            devices: Vec::new(),
            fail_capture: false,
        }),
        Box::new(MockExecutor {
            executed: Arc::clone(&executed),
            fail_with: None,
        }),
    );

    let mut rx = core.subscribe();

    let cmd = VoiceCommand::new(
        "Открыть блокнот",
        vec![TriggerPhrase::new("открой блокнот", Some(Locale::from("ru-RU")))],
        CommandAction::LaunchApp(AppTarget::new("org.gnome.TextEditor", "Блокнот")),
        Some("Открываю блокнот".to_owned()),
    );
    let cmd_id = cmd.id;
    core.handle_input(CoreInput::CreateCommand(cmd));
    let _ = drain_events(&mut rx);

    assert!(!core.is_activation_locked());
    core.handle_input(CoreInput::ActivateManually);
    assert_eq!(core.state(), AssistantState::Recognizing);
    assert!(core.is_activation_locked());

    // Повторная ручная активация во время выполнения должна игнорироваться.
    core.handle_input(CoreInput::ActivateManually);
    assert_eq!(core.state(), AssistantState::Recognizing);

    let frame = AudioFrame::new(vec![0; 320], 16_000, 1);
    core.process_speech_frames(&[frame]);

    assert_eq!(core.state(), AssistantState::Idle);
    assert!(!core.is_activation_locked());

    let events = drain_events(&mut rx);
    assert!(events.contains(&CoreEvent::StateChanged {
        from: AssistantState::Idle,
        to: AssistantState::Listening,
        is_activation_locked: true,
    }));
    assert!(events.contains(&CoreEvent::StateChanged {
        from: AssistantState::Listening,
        to: AssistantState::Recognizing,
        is_activation_locked: true,
    }));
    assert!(events.contains(&CoreEvent::PartialSpeechRecognized("открой".to_owned())));
    assert!(events.contains(&CoreEvent::CommandMatched(cmd_id)));
    assert!(events.contains(&CoreEvent::CommandExecuted(cmd_id)));
    assert!(events.contains(&CoreEvent::StateChanged {
        from: AssistantState::Speaking,
        to: AssistantState::Idle,
        is_activation_locked: false,
    }));

    assert_eq!(executed.lock().map(|g| g.len()).unwrap_or(0), 1);
    assert_eq!(
        spoken.lock().map(|g| g.clone()).unwrap_or_default(),
        vec!["Открываю блокнот".to_owned()]
    );
}

#[test]
fn wake_word_activation_and_disabled_command_exclusion() {
    let grammar = Arc::new(Mutex::new(Vec::new()));
    let spoken = Arc::new(Mutex::new(Vec::new()));
    let executed = Arc::new(Mutex::new(Vec::new()));

    let mut core = OrpheusCore::new(
        Box::new(MockWakeWord {
            trigger_next: true,
            stopped_count: Arc::new(Mutex::new(0)),
        }),
        Box::new(MockStt {
            partial: None,
            final_text: "тише".to_owned(),
            recorded_grammar: Arc::clone(&grammar),
        }),
        Box::new(MockTts {
            spoken: Arc::clone(&spoken),
        }),
        Box::new(MockAudio {
            devices: Vec::new(),
            fail_capture: false,
        }),
        Box::new(MockExecutor {
            executed: Arc::clone(&executed),
            fail_with: None,
        }),
    );

    let cmd = VoiceCommand::new(
        "Уменьшить громкость",
        vec![TriggerPhrase::new("тише", None)],
        CommandAction::SystemAction(SystemActionKind::VolumeDown),
        None,
    );
    let cmd_id = cmd.id;
    core.handle_input(CoreInput::CreateCommand(cmd));
    assert_eq!(
        grammar.lock().map(|g| g.clone()).unwrap_or_default(),
        vec!["тише".to_owned()]
    );

    // Выключаем команду без удаления — она остаётся в списке, но уходит из грамматики STT.
    core.handle_input(CoreInput::SetCommandEnabled {
        id: cmd_id,
        enabled: false,
    });
    assert_eq!(core.commands().len(), 1);
    assert!(!core.commands()[0].enabled);
    assert!(grammar.lock().map(|g| g.is_empty()).unwrap_or(false));

    let mut rx = core.subscribe();
    let frame = AudioFrame::new(vec![0; 160], 16_000, 1);
    assert!(core.process_wake_word_frame(&frame));
    core.process_speech_frames(&[frame]);

    let events = drain_events(&mut rx);
    assert!(events.contains(&CoreEvent::WakeWordDetected));
    assert!(events.contains(&CoreEvent::CommandNotRecognized("тише".to_owned())));
    assert_eq!(executed.lock().map(|g| g.len()).unwrap_or(0), 0);
    assert_eq!(core.state(), AssistantState::Idle);
}

#[test]
fn protected_apps_blocked_on_create_edit_import_and_execute() {
    let registry = ProtectedAppRegistry::with_builtin_defaults();

    let keepass = AppTarget::new("org.keepassxc.KeePassXC", "KeePassXC");
    let violation = registry.check_target(&keepass, SecurityCheckStage::Create);
    assert!(violation.is_some());
    assert_eq!(
        violation.as_ref().map(|v| v.category),
        Some(ProtectedCategory::PasswordManager)
    );

    let executed = Arc::new(Mutex::new(Vec::new()));
    let mut core = OrpheusCore::new(
        Box::new(MockWakeWord {
            trigger_next: false,
            stopped_count: Arc::new(Mutex::new(0)),
        }),
        Box::new(MockStt {
            partial: None,
            final_text: "открой банк".to_owned(),
            recorded_grammar: Arc::new(Mutex::new(Vec::new())),
        }),
        Box::new(MockTts {
            spoken: Arc::new(Mutex::new(Vec::new())),
        }),
        Box::new(MockAudio {
            devices: Vec::new(),
            fail_capture: false,
        }),
        Box::new(MockExecutor {
            executed: Arc::clone(&executed),
            fail_with: None,
        }),
    );

    let mut rx = core.subscribe();

    // 1. Create blocked
    let bank_cmd = VoiceCommand::new(
        "Банк",
        vec![TriggerPhrase::new("открой банк", None)],
        CommandAction::LaunchApp(AppTarget::new("ru.sberbankmobile", "СберБанк")),
        None,
    );
    core.handle_input(CoreInput::CreateCommand(bank_cmd.clone()));
    assert!(core.commands().is_empty());
    let events = drain_events(&mut rx);
    assert!(events.iter().any(|e| matches!(
        e,
        CoreEvent::ProtectedAppBlocked(v) if v.stage == SecurityCheckStage::Create
    )));

    // 2. Edit blocked
    let mut safe_cmd = VoiceCommand::new(
        "Калькулятор",
        vec![TriggerPhrase::new("открой банк", None)],
        CommandAction::LaunchApp(AppTarget::new("org.gnome.Calculator", "Калькулятор")),
        None,
    );
    core.handle_input(CoreInput::CreateCommand(safe_cmd.clone()));
    let _ = drain_events(&mut rx);

    safe_cmd.action = CommandAction::CloseApp(AppTarget::new("kaspersky", "Kaspersky"));
    core.handle_input(CoreInput::UpdateCommand(safe_cmd));
    let events = drain_events(&mut rx);
    assert!(events.iter().any(|e| matches!(
        e,
        CoreEvent::ProtectedAppBlocked(v) if v.stage == SecurityCheckStage::Edit
    )));

    // 3. Import blocked (плюс проверка валидации и импорта валидной команды)
    let dir = tempdir().expect("tempdir");
    let import_path = dir.path().join("commands.json");

    let valid_cmd = VoiceCommand::new(
        "Терминал",
        vec![TriggerPhrase::new("терминал", None)],
        CommandAction::SendHotkey {
            modifiers: vec![HotkeyModifier::Ctrl, HotkeyModifier::Alt],
            key: "T".to_owned(),
        },
        None,
    );
    let invalid_cmd = VoiceCommand::new(
        "   ",
        vec![],
        CommandAction::SystemAction(SystemActionKind::VolumeMute),
        None,
    );
    let bundle = CommandBundle::new(vec![valid_cmd, invalid_cmd, bank_cmd]);
    let json = serde_json::to_string_pretty(&bundle).expect("serialize");
    std::fs::write(&import_path, json).expect("write");

    core.handle_input(CoreInput::ImportCommands(import_path));
    let events = drain_events(&mut rx);
    let report = events.iter().find_map(|e| match e {
        CoreEvent::ImportCompleted(r) => Some(r),
        _ => None,
    });
    let report = report.expect("ImportCompleted event");
    assert_eq!(report.imported.len(), 1);
    assert!(!report.rejected_invalid.is_empty());
    assert_eq!(report.blocked_security.len(), 1);
    assert_eq!(report.blocked_security[0].stage, SecurityCheckStage::Import);

    // 4. Execute blocked (добавляем пользовательское правило уже после создания команды)
    core.protected_apps_mut()
        .add_user_rule(orpheus_core::ProtectedAppRule::new(
            ProtectedCategory::SensitiveData,
            vec![orpheus_core::AppMatcher::ExactIdentifier(
                "org.gnome.Calculator".to_owned(),
            )],
        ));
    core.handle_input(CoreInput::ActivateManually);
    core.process_speech_frames(&[AudioFrame::new(vec![0; 160], 16_000, 1)]);

    let events = drain_events(&mut rx);
    assert!(events.iter().any(|e| matches!(
        e,
        CoreEvent::ProtectedAppBlocked(v) if v.stage == SecurityCheckStage::Execute
    )));
    assert_eq!(executed.lock().map(|g| g.len()).unwrap_or(0), 0);
    assert_eq!(core.state(), AssistantState::Idle);
}

#[test]
fn audio_headset_independent_auto_switch_and_fallback() {
    let mut core = OrpheusCore::with_defaults();
    let mut rx = core.subscribe();

    let builtin_mic = AudioDevice {
        id: AudioDeviceId::from("builtin-mic"),
        name: "Built-in Mic".to_owned(),
        direction: AudioDirection::Input,
        kind: AudioDeviceKind::BuiltIn,
        is_system_default: true,
    };
    let builtin_spk = AudioDevice {
        id: AudioDeviceId::from("builtin-spk"),
        name: "Built-in Speakers".to_owned(),
        direction: AudioDirection::Output,
        kind: AudioDeviceKind::BuiltIn,
        is_system_default: true,
    };
    core.handle_input(CoreInput::AudioDevicesRefreshed(vec![
        builtin_mic.clone(),
        builtin_spk.clone(),
    ]));

    // Отключаем автопереключение ввода, но оставляем автопереключение вывода.
    core.handle_input(CoreInput::SetAutoSwitchInputOnHeadset(false));
    core.handle_input(CoreInput::SetAutoSwitchOutputOnHeadset(true));
    let _ = drain_events(&mut rx);

    let headset_mic = AudioDevice {
        id: AudioDeviceId::from("bt-mic"),
        name: "BT Headset Mic".to_owned(),
        direction: AudioDirection::Input,
        kind: AudioDeviceKind::Headset,
        is_system_default: false,
    };
    let headset_out = AudioDevice {
        id: AudioDeviceId::from("bt-out"),
        name: "BT Headphones".to_owned(),
        direction: AudioDirection::Output,
        kind: AudioDeviceKind::Headphones,
        is_system_default: false,
    };

    core.handle_input(CoreInput::AudioDeviceConnected(headset_mic));
    core.handle_input(CoreInput::AudioDeviceConnected(headset_out));

    let snap = core.snapshot();
    assert_eq!(snap.active_input_device, None);
    assert_eq!(snap.active_output_device, Some(AudioDeviceId::from("bt-out")));

    // При отключении наушников вывод возвращается на встроенные динамики.
    core.handle_input(CoreInput::AudioDeviceDisconnected(AudioDeviceId::from(
        "bt-out",
    )));
    let snap = core.snapshot();
    assert_eq!(
        snap.active_output_device,
        Some(AudioDeviceId::from("builtin-spk"))
    );

    let events = drain_events(&mut rx);
    assert!(events.contains(&CoreEvent::AudioRouteChanged {
        direction: AudioDirection::Output,
        device_id: Some(AudioDeviceId::from("builtin-spk")),
        reason: AudioRouteChangeReason::HeadsetDisconnectedFallbackToBuiltIn,
    }));
}

#[test]
fn power_policy_and_disable_optimization_flag() {
    let mut core = OrpheusCore::with_defaults();
    let mut rx = core.subscribe();

    core.handle_input(CoreInput::PowerStateChanged(PowerState::PowerSaver));
    assert_eq!(core.state(), AssistantState::Paused);
    assert!(core.snapshot().power_optimization_active);

    // При отключении оптимизации энергопотребления пауза снимается и оптимизация неактивна.
    core.handle_input(CoreInput::SetDisablePowerOptimization(true));
    assert_eq!(core.state(), AssistantState::Idle);
    assert!(!core.snapshot().power_optimization_active);

    let events = drain_events(&mut rx);
    assert!(events.contains(&CoreEvent::PowerProfileApplied {
        power_state: PowerState::PowerSaver,
        optimization_active: false,
    }));
}

#[test]
fn settings_import_soft_adaptation_and_reset_to_defaults() {
    let mut core = OrpheusCore::with_defaults();
    core.register_model(VoiceModel {
        id: ModelId::from("vosk-ru"),
        kind: ModelKind::Stt,
        languages: vec![Locale::from("ru-RU")],
        path: PathBuf::from("/models/vosk-ru"),
        size_bytes: 45_000_000,
        status: ModelStatus::Ready,
    });
    core.register_voice_profile(VoiceProfile {
        id: VoiceId::from("ru-irina"),
        name: "Ирина".to_owned(),
        language: Locale::from("ru-RU"),
        model_id: ModelId::from("vosk-ru"),
    });

    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");

    let mut foreign_settings = AppSettings::default();
    foreign_settings.appearance.theme = ThemeMode::Dark;
    foreign_settings.activation.sensitivity = 1.8;
    foreign_settings.audio.input_device_id = Some(AudioDeviceId::from("missing-mic"));
    foreign_settings.audio.output_device_id = Some(AudioDeviceId::from("missing-spk"));
    foreign_settings.audio.voice_profile_id = Some(VoiceId::from("missing-voice"));
    foreign_settings.language.active_models =
        vec![ModelId::from("vosk-ru"), ModelId::from("missing-model")];

    let bundle = SettingsBundle::new(foreign_settings);
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&bundle).expect("serialize"),
    )
    .expect("write");

    let mut rx = core.subscribe();
    core.handle_input(CoreInput::ImportSettings(path));

    let events = drain_events(&mut rx);
    let report = events
        .iter()
        .find_map(|e| match e {
            CoreEvent::SettingsImportCompleted(r) => Some(r),
            _ => None,
        })
        .expect("SettingsImportCompleted");

    assert!(report.applied);
    assert!(report.warnings.contains(
        &SettingsImportWarning::MissingInputDeviceFallback {
            device_id: AudioDeviceId::from("missing-mic"),
        }
    ));
    assert!(report.warnings.contains(
        &SettingsImportWarning::MissingOutputDeviceFallback {
            device_id: AudioDeviceId::from("missing-spk"),
        }
    ));
    assert!(report.warnings.contains(
        &SettingsImportWarning::MissingModelSkipped {
            model_id: ModelId::from("missing-model"),
        }
    ));
    assert!(report.warnings.contains(
        &SettingsImportWarning::MissingVoiceProfileFallback {
            voice_id: VoiceId::from("missing-voice"),
        }
    ));
    assert_eq!(core.settings().appearance.theme, ThemeMode::Dark);
    assert_eq!(core.settings().audio.input_device_id, None);
    assert_eq!(
        core.settings().language.active_models,
        vec![ModelId::from("vosk-ru")]
    );
    assert!((core.settings().activation.sensitivity - 1.0).abs() < f32::EPSILON);

    // Откат к неудаляемому базовому набору AppSettings::default().
    core.handle_input(CoreInput::ResetSettingsToDefaults);
    assert_eq!(core.settings(), &AppSettings::default());
    assert_eq!(core.settings().appearance.theme, ThemeMode::System);
}

#[test]
fn first_launch_creates_settings_file_and_subsequent_launch_restores_it() {
    let dir = tempdir().expect("tempdir");
    let settings_path = dir.path().join("orpheus").join("settings.json");
    assert!(!settings_path.exists());

    // Первый запуск: файла ещё нет -> создаётся автоматически, is_first_launch == true
    let mut first_core = OrpheusCore::with_defaults().with_settings_path(settings_path.clone());
    assert!(first_core.is_first_launch());
    assert!(first_core.snapshot().is_first_launch);
    assert!(settings_path.exists());

    // Изменяем настройки -> файл должен перезаписаться
    first_core.handle_input(CoreInput::SetTheme(ThemeMode::Dark));
    first_core.handle_input(CoreInput::SelectInputDevice(Some(AudioDeviceId::from(
        "usb-mic-1",
    ))));
    first_core.handle_input(CoreInput::SelectOutputDevice(Some(AudioDeviceId::from(
        "usb-spk-1",
    ))));
    first_core.handle_input(CoreInput::SetAutoSwitchInputOnHeadset(false));

    // Повторный запуск: файл уже существует -> is_first_launch == false, настройки восстановлены
    let second_core = OrpheusCore::with_defaults().with_settings_path(settings_path.clone());
    assert!(!second_core.is_first_launch());
    assert!(!second_core.snapshot().is_first_launch);
    assert_eq!(second_core.settings().appearance.theme, ThemeMode::Dark);
    assert_eq!(
        second_core.settings().audio.input_device_id,
        Some(AudioDeviceId::from("usb-mic-1"))
    );
    assert_eq!(
        second_core.settings().audio.output_device_id,
        Some(AudioDeviceId::from("usb-spk-1"))
    );
    assert!(!second_core.settings().audio.auto_switch_input_on_headset);
    assert_eq!(
        second_core.snapshot().active_input_device,
        Some(AudioDeviceId::from("usb-mic-1"))
    );
    assert_eq!(
        second_core.snapshot().active_output_device,
        Some(AudioDeviceId::from("usb-spk-1"))
    );
}

#[test]
fn commands_persist_across_create_update_toggle_delete_and_reload() {
    let dir = tempdir().expect("tempdir");
    let commands_path = dir.path().join("orpheus").join("commands.json");
    assert!(!commands_path.exists());

    // Первый запуск: файл команд создаётся автоматически
    let mut core = OrpheusCore::with_defaults().with_commands_path(commands_path.clone());
    assert!(commands_path.exists());
    assert!(core.commands().is_empty());

    // 1. Добавление команды сохраняется в файл
    let mut cmd1 = VoiceCommand::new(
        "Открыть калькулятор",
        vec![TriggerPhrase::new("калькулятор", None)],
        CommandAction::LaunchApp(AppTarget::new("org.gnome.Calculator", "Калькулятор")),
        None,
    );
    let cmd1_id = cmd1.id;
    let cmd2 = VoiceCommand::new(
        "Выключить звук",
        vec![TriggerPhrase::new("без звука", None)],
        CommandAction::SystemAction(SystemActionKind::VolumeMute),
        None,
    );
    let cmd2_id = cmd2.id;

    core.handle_input(CoreInput::CreateCommand(cmd1.clone()));
    core.handle_input(CoreInput::CreateCommand(cmd2));

    let reloaded = OrpheusCore::with_defaults().with_commands_path(commands_path.clone());
    assert_eq!(reloaded.commands().len(), 2);
    assert_eq!(reloaded.commands()[0].id, cmd1_id);
    assert_eq!(reloaded.commands()[1].id, cmd2_id);

    // 2. Изменение команды обновляет файл
    cmd1.name = "Запустить калькулятор".to_owned();
    cmd1.triggers = vec![TriggerPhrase::new("открой калькулятор", None)];
    core.handle_input(CoreInput::UpdateCommand(cmd1));

    let reloaded = OrpheusCore::with_defaults().with_commands_path(commands_path.clone());
    assert_eq!(reloaded.commands()[0].name, "Запустить калькулятор");
    assert_eq!(
        reloaded.commands()[0].triggers[0].text,
        "открой калькулятор"
    );

    // 3. Отключение и включение команды обновляет файл и STT-грамматику при загрузке
    core.handle_input(CoreInput::SetCommandEnabled {
        id: cmd1_id,
        enabled: false,
    });

    let grammar = Arc::new(Mutex::new(Vec::new()));
    let reloaded_with_stt = OrpheusCore::new(
        Box::new(MockWakeWord {
            trigger_next: false,
            stopped_count: Arc::new(Mutex::new(0)),
        }),
        Box::new(MockStt {
            partial: None,
            final_text: String::new(),
            recorded_grammar: Arc::clone(&grammar),
        }),
        Box::new(MockTts {
            spoken: Arc::new(Mutex::new(Vec::new())),
        }),
        Box::new(MockAudio {
            devices: Vec::new(),
            fail_capture: false,
        }),
        Box::new(MockExecutor {
            executed: Arc::new(Mutex::new(Vec::new())),
            fail_with: None,
        }),
    )
    .with_commands_path(commands_path.clone());
    assert!(!reloaded_with_stt.commands()[0].enabled);
    assert!(reloaded_with_stt.commands()[1].enabled);
    assert_eq!(
        grammar.lock().map(|g| g.clone()).unwrap_or_default(),
        vec!["без звука".to_owned()]
    );

    core.handle_input(CoreInput::SetCommandEnabled {
        id: cmd1_id,
        enabled: true,
    });
    let reloaded = OrpheusCore::with_defaults().with_commands_path(commands_path.clone());
    assert!(reloaded.commands()[0].enabled);

    // 4. Удаление команды обновляет файл
    core.handle_input(CoreInput::DeleteCommand(cmd1_id));
    let reloaded = OrpheusCore::with_defaults().with_commands_path(commands_path.clone());
    assert_eq!(reloaded.commands().len(), 1);
    assert_eq!(reloaded.commands()[0].id, cmd2_id);

    // 5. Импорт команд также сохраняет обновлённый список в файл
    let import_path = dir.path().join("import.json");
    let imported_cmd = VoiceCommand::new(
        "Громче",
        vec![TriggerPhrase::new("громче", None)],
        CommandAction::SystemAction(SystemActionKind::VolumeUp),
        None,
    );
    let imported_id = imported_cmd.id;
    let import_bundle = CommandBundle::new(vec![imported_cmd]);
    std::fs::write(
        &import_path,
        serde_json::to_string_pretty(&import_bundle).expect("serialize"),
    )
    .expect("write");

    core.handle_input(CoreInput::ImportCommands(import_path));
    let reloaded = OrpheusCore::with_defaults().with_commands_path(commands_path);
    assert_eq!(reloaded.commands().len(), 2);
    assert!(reloaded.commands().iter().any(|c| c.id == imported_id));
}

#[test]
fn loading_commands_file_filters_invalid_and_protected_entries() {
    let dir = tempdir().expect("tempdir");
    let commands_path = dir.path().join("commands.json");

    let valid = VoiceCommand::new(
        "Тише",
        vec![TriggerPhrase::new("тише", None)],
        CommandAction::SystemAction(SystemActionKind::VolumeDown),
        None,
    );
    let invalid = VoiceCommand::new(
        "   ",
        vec![],
        CommandAction::SystemAction(SystemActionKind::VolumeUp),
        None,
    );
    let protected = VoiceCommand::new(
        "Банк",
        vec![TriggerPhrase::new("открой банк", None)],
        CommandAction::LaunchApp(AppTarget::new("ru.sberbankmobile", "СберБанк")),
        None,
    );

    let bundle = CommandBundle::new(vec![valid.clone(), invalid, protected]);
    std::fs::write(
        &commands_path,
        serde_json::to_string_pretty(&bundle).expect("serialize"),
    )
    .expect("write");

    let core = OrpheusCore::with_defaults().with_commands_path(commands_path);
    assert_eq!(core.commands().len(), 1);
    assert_eq!(core.commands()[0].id, valid.id);
}

#[test]
fn keyword_matching_finds_keyword_in_sentence_and_rejects_unmatched_phrase() {
    assert!(orpheus_core::contains_keyword(
        "Пожалуйста, открой браузер прямо сейчас!",
        "браузер"
    ));
    assert!(orpheus_core::contains_keyword(
        "Можешь сделать погромче, пожалуйста",
        "сделать погромче"
    ));
    assert!(!orpheus_core::contains_keyword("персонаж", "сон"));
    assert!(!orpheus_core::contains_keyword("просто обычная фраза", "браузер"));

    let spoken = Arc::new(Mutex::new(Vec::new()));
    let executed = Arc::new(Mutex::new(Vec::new()));
    let mut core = OrpheusCore::new(
        Box::new(MockWakeWord {
            trigger_next: false,
            stopped_count: Arc::new(Mutex::new(0)),
        }),
        Box::new(MockStt {
            partial: None,
            final_text: "Орфей, пожалуйста, выключи звук на компьютере!".to_owned(),
            recorded_grammar: Arc::new(Mutex::new(Vec::new())),
        }),
        Box::new(MockTts {
            spoken: Arc::clone(&spoken),
        }),
        Box::new(MockAudio {
            devices: Vec::new(),
            fail_capture: false,
        }),
        Box::new(MockExecutor {
            executed: Arc::clone(&executed),
            fail_with: None,
        }),
    );

    let cmd_short = VoiceCommand::new(
        "Громкость",
        vec![TriggerPhrase::new("звук", None)],
        CommandAction::SystemAction(SystemActionKind::VolumeUp),
        None,
    );
    let cmd_specific = VoiceCommand::new(
        "Отключить звук",
        vec![
            TriggerPhrase::new("выключи звук", None),
            TriggerPhrase::new("тишина", None),
        ],
        CommandAction::SystemAction(SystemActionKind::VolumeMute),
        None,
    );
    let specific_id = cmd_specific.id;

    core.handle_input(CoreInput::CreateCommand(cmd_short));
    core.handle_input(CoreInput::CreateCommand(cmd_specific));

    let mut rx = core.subscribe();
    core.handle_input(CoreInput::ActivateManually);
    core.process_speech_frames(&[AudioFrame::new(vec![0; 160], 16_000, 1)]);

    let events = drain_events(&mut rx);
    assert!(events.contains(&CoreEvent::CommandMatched(specific_id)));
    assert!(events.contains(&CoreEvent::CommandExecuted(specific_id)));

    // Фраза без ключевых слов -> сообщение о том, что команда не распознана.
    let spoken_unmatched = Arc::new(Mutex::new(Vec::new()));
    let mut core_unmatched = OrpheusCore::new(
        Box::new(MockWakeWord {
            trigger_next: false,
            stopped_count: Arc::new(Mutex::new(0)),
        }),
        Box::new(MockStt {
            partial: None,
            final_text: "Какая сегодня погода на улице".to_owned(),
            recorded_grammar: Arc::new(Mutex::new(Vec::new())),
        }),
        Box::new(MockTts {
            spoken: Arc::clone(&spoken_unmatched),
        }),
        Box::new(MockAudio {
            devices: Vec::new(),
            fail_capture: false,
        }),
        Box::new(MockExecutor {
            executed: Arc::new(Mutex::new(Vec::new())),
            fail_with: None,
        }),
    );

    let cmd = VoiceCommand::new(
        "Открыть браузер",
        vec![TriggerPhrase::new("браузер", None)],
        CommandAction::LaunchApp(AppTarget::new("firefox.desktop", "Firefox")),
        None,
    );
    core_unmatched.handle_input(CoreInput::CreateCommand(cmd));

    let mut rx_unmatched = core_unmatched.subscribe();
    core_unmatched.handle_input(CoreInput::ActivateManually);
    core_unmatched.process_speech_frames(&[AudioFrame::new(vec![0; 160], 16_000, 1)]);

    let events_unmatched = drain_events(&mut rx_unmatched);
    assert!(events_unmatched.contains(&CoreEvent::CommandNotRecognized(
        "Какая сегодня погода на улице".to_owned()
    )));
    assert_eq!(
        spoken_unmatched.lock().map(|g| g.clone()).unwrap_or_default(),
        vec!["Команда не распознана".to_owned()]
    );
}
