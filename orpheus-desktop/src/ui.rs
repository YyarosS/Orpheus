use orpheus_core::{
    AssistantState, CoreEvent, CoreInput, CoreSnapshot, OrpheusCore, PowerState, ThemeMode,
};
use tokio::sync::broadcast;

use crate::platform::TrayService;

/// Проекция `CoreSnapshot` для отображения в тонком Slint UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopViewState {
    pub state_label: String,
    pub is_activation_locked: bool,
    pub is_paused: bool,
    pub power_label: String,
    pub theme_label: String,
    pub commands_count: usize,
    pub status_message: String,
    pub security_alert: String,
}

/// Тонкий десктопный UI-контроллер на Linux (`DesktopUISlint` из `UML.md`).
/// Не содержит бизнес-логики: отправляет `CoreInput`, принимает `CoreEvent`, рендерит `CoreSnapshot`.
pub struct DesktopUISlint {
    pub tray: TrayService,
    core: OrpheusCore,
    event_rx: broadcast::Receiver<CoreEvent>,
    last_status_message: String,
    security_alert: String,
}

impl DesktopUISlint {
    #[must_use]
    pub fn new(core: OrpheusCore) -> Self {
        let event_rx = core.subscribe();
        Self {
            tray: TrayService::new(),
            core,
            event_rx,
            last_status_message: "Готов к работе".to_owned(),
            security_alert: String::new(),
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
                self.last_status_message = format!("Состояние: {label}");
            }
            CoreEvent::WakeWordDetected => {
                self.last_status_message = "Ключевое слово обнаружено".to_owned();
            }
            CoreEvent::PartialSpeechRecognized(text) => {
                self.last_status_message = format!("Распознаётся: {text}");
            }
            CoreEvent::FinalSpeechRecognized(text) => {
                self.last_status_message = format!("Распознано: {text}");
            }
            CoreEvent::CommandMatched(id) => {
                self.last_status_message = format!("Команда найдена ({id})");
            }
            CoreEvent::CommandNotRecognized(text) => {
                self.last_status_message = format!("Команда не распознана: {text}");
            }
            CoreEvent::CommandExecuted(id) => {
                self.security_alert.clear();
                self.last_status_message = format!("Команда выполнена ({id})");
            }
            CoreEvent::CommandExecutionFailed { reason, .. } => {
                self.last_status_message = format!("Ошибка выполнения: {reason}");
            }
            CoreEvent::CommandsUpdated => {
                self.last_status_message = format!(
                    "Список команд обновлён (всего: {})",
                    self.core.commands().len()
                );
            }
            CoreEvent::ProtectedAppBlocked(violation) => {
                self.security_alert = violation.message.clone();
            }
            CoreEvent::SettingsUpdated(_) => {
                self.last_status_message = "Настройки обновлены".to_owned();
            }
            CoreEvent::AudioError(err) => {
                self.last_status_message = format!("Ошибка аудио: {err}");
            }
            CoreEvent::PowerProfileApplied {
                power_state,
                optimization_active,
            } => {
                self.last_status_message = format!(
                    "Питание: {} (оптимизация: {})",
                    format_power(*power_state),
                    if *optimization_active { "вкл" } else { "выкл" }
                );
            }
            _ => {}
        }
    }

    /// Возвращает актуальный `CoreSnapshot` из ядра.
    #[must_use]
    pub fn snapshot(&self) -> CoreSnapshot {
        self.core.snapshot()
    }

    /// Формирует состояние отображения для Slint на основе `CoreSnapshot`.
    #[must_use]
    pub fn render(&self, snapshot: &CoreSnapshot) -> DesktopViewState {
        DesktopViewState {
            state_label: format_state(snapshot.state).to_owned(),
            is_activation_locked: snapshot.is_activation_locked,
            is_paused: snapshot.state == AssistantState::Paused,
            power_label: format!(
                "{} ({})",
                format_power(snapshot.power_state),
                if snapshot.power_optimization_active {
                    "оптимизация активна"
                } else {
                    "без ограничений"
                }
            ),
            theme_label: format_theme(snapshot.settings.appearance.theme).to_owned(),
            commands_count: self.core.commands().len(),
            status_message: self.last_status_message.clone(),
            security_alert: self.security_alert.clone(),
        }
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

fn format_power(power: PowerState) -> &'static str {
    match power {
        PowerState::AcPower => "От сети",
        PowerState::Battery => "Батарея",
        PowerState::PowerSaver => "Энергосбережение",
    }
}

fn format_theme(theme: ThemeMode) -> &'static str {
    match theme {
        ThemeMode::System => "Системная",
        ThemeMode::Light => "Светлая",
        ThemeMode::Dark => "Тёмная",
    }
}
