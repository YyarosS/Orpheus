mod platform;
mod ui;

use std::cell::RefCell;
use std::rc::Rc;

use orpheus_core::{
    CoreInput, NoopTtsEngine, NoopWakeWordEngine, OrpheusCore, VoskSttEngine,
};
use slint::ComponentHandle;

use crate::platform::{LinuxAudioBackend, LinuxSystemActionExecutor};
use crate::ui::DesktopUISlint;

slint::include_modules!();

fn apply_view_state(window: &MainWindow, controller: &DesktopUISlint) {
    let snapshot = controller.snapshot();
    let view = controller.render(&snapshot);
    window.set_state_label(view.state_label.into());
    window.set_is_activation_locked(view.is_activation_locked);
    window.set_is_paused(view.is_paused);
    window.set_power_label(view.power_label.into());
    window.set_theme_label(view.theme_label.into());
    window.set_commands_count(view.commands_count as i32);
    window.set_status_message(view.status_message.into());
    window.set_security_alert(view.security_alert.into());
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let core = OrpheusCore::new(
        Box::new(NoopWakeWordEngine::default()),
        Box::new(VoskSttEngine::new(Vec::new())),
        Box::new(NoopTtsEngine::default()),
        Box::new(LinuxAudioBackend::new()),
        Box::new(LinuxSystemActionExecutor),
    );
    let controller = Rc::new(RefCell::new(DesktopUISlint::new(core)));

    let window = MainWindow::new()?;
    apply_view_state(&window, &controller.borrow());

    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_activate_manually(move || {
            let mut ctrl_mut = ctrl.borrow_mut();
            ctrl_mut.send_input(CoreInput::ActivateManually);
            if let Some(win) = weak.upgrade() {
                apply_view_state(&win, &ctrl_mut);
            }
        });
    }

    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_toggle_pause(move || {
            let mut ctrl_mut = ctrl.borrow_mut();
            let input = if ctrl_mut.snapshot().state == orpheus_core::AssistantState::Paused {
                CoreInput::ResumeListening
            } else {
                CoreInput::PauseListening
            };
            ctrl_mut.send_input(input);
            if let Some(win) = weak.upgrade() {
                apply_view_state(&win, &ctrl_mut);
            }
        });
    }

    {
        let ctrl = Rc::clone(&controller);
        let weak = window.as_weak();
        window.on_reset_settings(move || {
            let mut ctrl_mut = ctrl.borrow_mut();
            ctrl_mut.send_input(CoreInput::ResetSettingsToDefaults);
            if let Some(win) = weak.upgrade() {
                apply_view_state(&win, &ctrl_mut);
            }
        });
    }

    window.run()?;
    Ok(())
}
