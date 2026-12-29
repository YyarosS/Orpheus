use thiserror::Error;

/// Типизированные ошибки ядра `orpheus-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Ошибка аудио-подсистемы: {0}")]
    Audio(String),

    #[error("Ошибка движка ключевого слова: {0}")]
    WakeWord(String),

    #[error("Ошибка движка распознавания речи (STT): {0}")]
    Stt(String),

    #[error("Ошибка движка синтеза речи (TTS): {0}")]
    Tts(String),

    #[error("Ошибка выполнения системного действия: {0}")]
    ActionExecution(String),

    #[error("Ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),

    #[error("Ошибка сериализации JSON: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Неподдерживаемая версия схемы: {0}")]
    UnsupportedSchemaVersion(u32),
}
