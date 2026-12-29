mod platform;
mod ui;

use std::cell::RefCell;
use std::rc::Rc;

use orpheus_core::{
    AudioDeviceId, CommandAction, CommandId, CoreInput, LanguageMode, Locale, NoopTtsEngine,
    NoopWakeWordEngine, OrpheusCore, ThemeMode, VoskSttEngine,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::platform::{LinuxAudioBackend, LinuxSystemActionExecutor};
use crate::ui::{DesktopScreen, DesktopUISlint, builtin_system_actions};

slint::include_modules!();

fn apply_view_state(window: &MainWindow, controller: &DesktopUISlint) {
    let snapshot = controller.snapshot();
    let view = controller.render(&snapshot);

    window.set_current_screen(view.current_screen as i32);
    window.set_is_dark_theme(view.is_dark_theme);
    window.global::<Theme>().set_dark(view.is_dark_theme);

    // Welcome
    window.set_welcome_input_name(view.welcome_input_name.into());
    window.set_welcome_output_name(view.welcome_output_name.into());
    window.set_welcome_other_inputs(ModelRc::new(VecModel::from(
        view.welcome_other_inputs
            .into_iter()
            .map(|d| AudioDeviceItem {
                id: d.id.0.into(),
                name: d.name.into(),
                kind_label: format!("{:?}", d.kind).into(),
            })
            .collect::<Vec<_>>(),
    )));
    window.set_welcome_other_outputs(ModelRc::new(VecModel::from(
        view.welcome_other_outputs
            .into_iter()
            .map(|d| AudioDeviceItem {
                id: d.id.0.into(),
                name: d.name.into(),
                kind_label: format!("{:?}", d.kind).into(),
            })
            .collect::<Vec<_>>(),
    )));

    // Main
    window.set_button_state(view.button_state as i32);
    window.set_is_activation_locked(view.is_activation_locked);
    window.set_status_title(view.status_title.into());
    window.set_status_subtitle(view.status_subtitle.into());
    window.set_info_pill_text(view.info_pill_text.into());
    window.set_security_alert(view.security_alert.into());

    // Settings — Interface
    window.set_theme_mode_index(view.theme_mode_index);
    window.set_autostart_enabled(view.autostart_enabled);
    window.set_minimize_to_tray(view.minimize_to_tray);
    window.set_power_adaptation_enabled(view.power_adaptation_enabled);
    window.set_settings_feedback(view.settings_feedback.into());

    // Settings — Audio
    window.set_input_device_names(to_string_model(view.input_device_names));
    window.set_selected_input_index(view.selected_input_index);
    window.set_output_device_names(to_string_model(view.output_device_names));
    window.set_selected_output_index(view.selected_output_index);
    window.set_auto_switch_input(view.auto_switch_input);
    window.set_auto_switch_output(view.auto_switch_output);
    window.set_mic_test_status(view.mic_test_status.into());

    // Settings — Models
    window.set_language_options(to_string_model(view.language_options));
    window.set_selected_language_index(view.selected_language_index);
    window.set_stt_model_options(to_string_model(view.stt_model_options));
    window.set_selected_stt_index(view.selected_stt_index);
    window.set_extra_models_summary(view.extra_models_summary.into());
    window.set_tts_voice_options(to_string_model(view.tts_voice_options));
    window.set_selected_tts_index(view.selected_tts_index);
    window.set_wake_word_enabled(view.wake_word_enabled);

    // Settings — Commands
    window.set_commands(ModelRc::new(VecModel::from(
        view.commands
            .into_iter()
            .map(|c| CommandListItem {
                id: c.id.into(),
                name: c.name.into(),
                action_summary: c.action_summary.into(),
                enabled: c.enabled,
                selected: c.selected,
            })
            .collect::<Vec<_>>(),
    )));
    window.set_selected_commands_count(view.selected_commands_count);
    window.set_all_commands_selected(view.all_commands_selected);

    // Command Editor
    window.set_editor_is_editing(view.editor_is_editing);
    window.set_editor_keywords(ModelRc::new(VecModel::from(
        view.editor_keywords
            .into_iter()
            .map(|kw| KeywordListItem {
                text: kw.text.into(),
                selected: kw.selected,
            })
            .collect::<Vec<_>>(),
    )));
    window.set_editor_selected_keywords_count(view.editor_selected_keywords_count);
    window.set_editor_is_adding_keyword(view.editor_is_adding_keyword);
    window.set_editor_validation_error(view.editor_validation_error.into());
    window.set_editor_app_candidates(ModelRc::new(VecModel::from(
        view.app_candidates
            .into_iter()
            .map(|a| AppCandidateItem {
                identifier: a.identifier.into(),
                display_name: a.display_name.into(),
                category: a.category.into(),
                is_protected: a.is_protected,
            })
            .collect::<Vec<_>>(),
    )));
    window.set_editor_system_actions(ModelRc::new(VecModel::from(
        builtin_system_actions()
            .into_iter()
            .map(|s| SystemActionItem {
                key: s.key.into(),
                title: s.title.into(),
                subtitle: s.subtitle.into(),
            })
            .collect::<Vec<_>>(),
    )));
}

fn to_string_model(items: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let mut core = OrpheusCore::new(
        Box::new(NoopWakeWordEngine::default()),
        Box::new(VoskSttEngine::new(Vec::new())),
        Box::new(NoopTtsEngine::default()),
        Box::new(LinuxAudioBackend::new()),
        Box::new(LinuxSystemActionExecutor),
    );
    if let Some(settings_path) = orpheus_core::default_settings_path() {
        core.load_or_init_settings(settings_path);
    }
    if let Some(commands_path) = orpheus_core::default_commands_path() {
        core.load_or_init_commands(commands_path);
    }
    let controller = Rc::new(RefCell::new(DesktopUISlint::new(core)));

    let window = MainWindow::new()?;
    apply_view_state(&window, &controller.borrow());

    // === Welcome ===
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_welcome_select_input(move |id| {
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::SelectInputDevice(Some(AudioDeviceId(
                id.to_string(),
            ))));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_welcome_select_output(move |id| {
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::SelectOutputDevice(Some(AudioDeviceId(
                id.to_string(),
            ))));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_welcome_confirm(move || {
            let mut c = ctrl.borrow_mut();
            c.set_screen(DesktopScreen::Main);
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }

    // === Main ===
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_activate_manually(move || {
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::ActivateManually);
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_dismiss_security_alert(move || {
            let mut c = ctrl.borrow_mut();
            c.dismiss_security_alert();
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_open_settings(move || {
            let mut c = ctrl.borrow_mut();
            c.set_screen(DesktopScreen::Settings);
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_close_settings(move || {
            let mut c = ctrl.borrow_mut();
            c.set_screen(DesktopScreen::Main);
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }

    // === Settings: Interface ===
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_select_theme_mode(move |idx| {
            let mode = match idx {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => ThemeMode::System,
            };
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::SetTheme(mode));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_autostart(move |enabled| {
            let mut c = ctrl.borrow_mut();
            let mut bg = c.snapshot().settings.background;
            bg.autostart = enabled;
            c.send_input(CoreInput::UpdateBackgroundSettings(bg));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_minimize_to_tray(move |enabled| {
            let mut c = ctrl.borrow_mut();
            let mut bg = c.snapshot().settings.background;
            bg.minimize_to_tray_or_background = enabled;
            c.send_input(CoreInput::UpdateBackgroundSettings(bg));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_power_adaptation(move |enabled| {
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::SetDisablePowerOptimization(!enabled));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_export_settings(move || {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("orpheus-settings.json")
                .add_filter("JSON", &["json"])
                .save_file()
            {
                let mut c = ctrl.borrow_mut();
                c.send_input(CoreInput::ExportSettings(path));
                if let Some(w) = weak.upgrade() {
                    apply_view_state(&w, &c);
                }
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_import_settings(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .pick_file()
            {
                let mut c = ctrl.borrow_mut();
                c.send_input(CoreInput::ImportSettings(path));
                if let Some(w) = weak.upgrade() {
                    apply_view_state(&w, &c);
                }
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_reset_settings(move || {
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::ResetSettingsToDefaults);
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }

    // === Settings: Audio ===
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_select_input_device_index(move |idx| {
            let mut c = ctrl.borrow_mut();
            let device_id = if idx <= 0 {
                None
            } else {
                c.input_devices()
                    .get((idx - 1) as usize)
                    .map(|d| d.id.clone())
            };
            c.send_input(CoreInput::SelectInputDevice(device_id));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_select_output_device_index(move |idx| {
            let mut c = ctrl.borrow_mut();
            let device_id = if idx <= 0 {
                None
            } else {
                c.output_devices()
                    .get((idx - 1) as usize)
                    .map(|d| d.id.clone())
            };
            c.send_input(CoreInput::SelectOutputDevice(device_id));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_auto_switch_input(move |enabled| {
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::SetAutoSwitchInputOnHeadset(enabled));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_auto_switch_output(move |enabled| {
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::SetAutoSwitchOutputOnHeadset(enabled));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_test_microphone(move || {
            let mut c = ctrl.borrow_mut();
            c.set_mic_test_status("Микрофон готов к захвату (16 кГц, локально)");
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }

    // === Settings: Models ===
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_select_language_index(move |idx| {
            let mode = match idx {
                1 => LanguageMode::Manual(Locale("ru-RU".to_owned())),
                2 => LanguageMode::Manual(Locale("en-US".to_owned())),
                _ => LanguageMode::SystemDefault,
            };
            let mut c = ctrl.borrow_mut();
            c.send_input(CoreInput::SetLanguageMode(mode));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_wake_word(move |enabled| {
            let mut c = ctrl.borrow_mut();
            let mut settings = c.snapshot().settings;
            settings.activation.wake_word_enabled = enabled;
            c.send_input(CoreInput::UpdateSettings(settings));
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_add_language_model(move || {
            let mut c = ctrl.borrow_mut();
            c.set_settings_feedback(
                "Подключение дополнительных локальных моделей доступно через каталог моделей",
            );
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_preview_tts_voice(move || {
            let mut c = ctrl.borrow_mut();
            c.set_settings_feedback("Предпросмотр локального голоса TTS");
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }

    // === Settings: Commands ===
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_select_all_commands(move || {
            let mut c = ctrl.borrow_mut();
            c.toggle_select_all_commands();
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_command_enabled(move |id_str, enabled| {
            if let Ok(id) = id_str.parse::<CommandId>() {
                let mut c = ctrl.borrow_mut();
                c.send_input(CoreInput::SetCommandEnabled { id, enabled });
                if let Some(w) = weak.upgrade() {
                    apply_view_state(&w, &c);
                }
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_command_selected(move |id_str| {
            if let Ok(id) = id_str.parse::<CommandId>() {
                let mut c = ctrl.borrow_mut();
                c.toggle_command_selected(id);
                if let Some(w) = weak.upgrade() {
                    apply_view_state(&w, &c);
                }
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_disable_selected_commands(move || {
            let mut c = ctrl.borrow_mut();
            c.disable_selected_commands();
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_delete_selected_commands(move || {
            let mut c = ctrl.borrow_mut();
            c.delete_selected_commands();
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_import_commands(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .pick_file()
            {
                let mut c = ctrl.borrow_mut();
                c.send_input(CoreInput::ImportCommands(path));
                if let Some(w) = weak.upgrade() {
                    apply_view_state(&w, &c);
                }
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_export_commands(move || {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("orpheus-commands.json")
                .add_filter("JSON", &["json"])
                .save_file()
            {
                let mut c = ctrl.borrow_mut();
                c.send_input(CoreInput::ExportCommands(path));
                if let Some(w) = weak.upgrade() {
                    apply_view_state(&w, &c);
                }
            }
        });
    }

    // === Command Editor ===
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_open_create_command(move || {
            let mut c = ctrl.borrow_mut();
            c.start_create_command();
            if let Some(w) = weak.upgrade() {
                w.set_editor_name("".into());
                w.set_editor_new_keyword("".into());
                w.set_editor_command_type(0);
                w.set_editor_app_action_mode(0);
                w.set_editor_selected_app_index(0);
                w.set_editor_selected_system_action_index(0);
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_open_edit_command(move |id_str| {
            let Ok(id) = id_str.parse::<CommandId>() else {
                return;
            };
            let mut c = ctrl.borrow_mut();
            let Some(cmd) = c.start_edit_command(id) else {
                return;
            };
            if let Some(w) = weak.upgrade() {
                w.set_editor_name(cmd.name.clone().into());
                w.set_editor_new_keyword("".into());

                match &cmd.action {
                    CommandAction::LaunchApp(target) => {
                        w.set_editor_command_type(0);
                        w.set_editor_app_action_mode(0);
                        let idx = c
                            .installed_apps()
                            .iter()
                            .position(|a| a.identifier == target.identifier)
                            .unwrap_or(0);
                        w.set_editor_selected_app_index(idx as i32);
                    }
                    CommandAction::CloseApp(target) => {
                        w.set_editor_command_type(0);
                        w.set_editor_app_action_mode(1);
                        let idx = c
                            .installed_apps()
                            .iter()
                            .position(|a| a.identifier == target.identifier)
                            .unwrap_or(0);
                        w.set_editor_selected_app_index(idx as i32);
                    }
                    CommandAction::SystemAction(kind) => {
                        w.set_editor_command_type(1);
                        let idx = builtin_system_actions()
                            .iter()
                            .position(|s| &s.kind == kind)
                            .unwrap_or(0);
                        w.set_editor_selected_system_action_index(idx as i32);
                    }
                    _ => {}
                }
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_editor_cancel(move || {
            let mut c = ctrl.borrow_mut();
            c.set_screen(DesktopScreen::Settings);
            if let Some(w) = weak.upgrade() {
                w.set_settings_section(3);
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_editor_save(move || {
            let Some(w) = weak.upgrade() else {
                return;
            };
            let name = w.get_editor_name().to_string();
            let cmd_type = w.get_editor_command_type();
            let app_mode = w.get_editor_app_action_mode();
            let app_idx = w.get_editor_selected_app_index();
            let sys_idx = w.get_editor_selected_system_action_index();

            let mut c = ctrl.borrow_mut();
            if c.save_editor_command(&name, cmd_type, app_mode, app_idx, sys_idx) {
                w.set_settings_section(3);
            }
            apply_view_state(&w, &c);
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_editor_start_add_keyword(move || {
            let mut c = ctrl.borrow_mut();
            c.start_add_keyword();
            if let Some(w) = weak.upgrade() {
                w.set_editor_new_keyword("".into());
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_editor_save_new_keyword(move |kw| {
            let mut c = ctrl.borrow_mut();
            c.save_editor_keyword(&kw);
            if let Some(w) = weak.upgrade() {
                w.set_editor_new_keyword("".into());
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_editor_toggle_keyword_selected(move |idx| {
            if idx >= 0 {
                let mut c = ctrl.borrow_mut();
                c.toggle_keyword_selected(idx as usize);
                if let Some(w) = weak.upgrade() {
                    apply_view_state(&w, &c);
                }
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_editor_delete_selected_keywords(move || {
            let mut c = ctrl.borrow_mut();
            c.delete_selected_keywords();
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }
    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_editor_protected_app_clicked(move |name| {
            let mut c = ctrl.borrow_mut();
            c.notify_protected_app_clicked(&name);
            if let Some(w) = weak.upgrade() {
                apply_view_state(&w, &c);
            }
        });
    }

    window.run()?;
    Ok(())
}
