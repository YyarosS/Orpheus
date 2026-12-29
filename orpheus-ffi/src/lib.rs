//! Тонкий FFI-слой (`flutter_rust_bridge`) для подключения мобильного UI (Flutter) к `orpheus-core`.

use std::sync::{Mutex, OnceLock};

use orpheus_core::{CoreEvent, CoreInput, CoreSnapshot, OrpheusCore};
use tokio::sync::broadcast;

/// Состояние сессии FFI-моста: хранит экземпляр `OrpheusCore` и подписку на события.
struct BridgeSession {
    core: OrpheusCore,
    event_rx: broadcast::Receiver<CoreEvent>,
}

impl BridgeSession {
    fn new() -> Self {
        let core = OrpheusCore::with_defaults();
        let event_rx = core.subscribe();
        Self { core, event_rx }
    }
}

static SESSION: OnceLock<Mutex<BridgeSession>> = OnceLock::new();

fn session() -> &'static Mutex<BridgeSession> {
    SESSION.get_or_init(|| Mutex::new(BridgeSession::new()))
}

/// Отправляет сериализованный в JSON `CoreInput` в `OrpheusCore`.
pub fn send_input_json(input_json: String) -> Result<(), String> {
    let input: CoreInput =
        serde_json::from_str(&input_json).map_err(|err| format!("Ошибка разбора CoreInput: {err}"))?;
    let mut guard = session()
        .lock()
        .map_err(|_| "Блокировка OrpheusCore повреждена".to_owned())?;
    guard.core.handle_input(input);
    Ok(())
}

/// Возвращает текущий снимок `CoreSnapshot` в формате JSON.
pub fn snapshot_json() -> Result<String, String> {
    let guard = session()
        .lock()
        .map_err(|_| "Блокировка OrpheusCore повреждена".to_owned())?;
    let snapshot: CoreSnapshot = guard.core.snapshot();
    serde_json::to_string(&snapshot).map_err(|err| format!("Ошибка сериализации CoreSnapshot: {err}"))
}

/// Вычитывает накопившиеся события `CoreEvent` и возвращает их JSON-массивом.
pub fn drain_events_json() -> Result<String, String> {
    let mut guard = session()
        .lock()
        .map_err(|_| "Блокировка OrpheusCore повреждена".to_owned())?;
    let mut events = Vec::new();
    while let Ok(ev) = guard.event_rx.try_recv() {
        events.push(ev);
    }
    serde_json::to_string(&events).map_err(|err| format!("Ошибка сериализации CoreEvent: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_bridge_roundtrip_snapshot_and_events() {
        let pause = serde_json::to_string(&CoreInput::PauseListening).expect("serialize");
        assert!(send_input_json(pause).is_ok());

        let snap_str = snapshot_json().expect("snapshot");
        let snap: CoreSnapshot = serde_json::from_str(&snap_str).expect("deserialize");
        assert_eq!(snap.state, orpheus_core::AssistantState::Paused);

        let events_str = drain_events_json().expect("events");
        let events: Vec<CoreEvent> = serde_json::from_str(&events_str).expect("deserialize");
        assert!(!events.is_empty());

        let resume = serde_json::to_string(&CoreInput::ResumeListening).expect("serialize");
        assert!(send_input_json(resume).is_ok());
    }
}
