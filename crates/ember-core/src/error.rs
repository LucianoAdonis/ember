use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Locked(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("engine error: {0}")]
    Engine(String),
    #[error("{}", http_text(.0))]
    Http(#[from] reqwest::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Plain-language text for network failures; the raw URL error helps nobody.
fn http_text(e: &reqwest::Error) -> String {
    if e.is_connect() {
        "Can't reach the engine. Is it running? Start LM Studio, Ollama or your server, or pick another engine under Engines.".into()
    } else if e.is_timeout() {
        "The engine took too long to answer. A smaller model or a shorter reply length may help."
            .into()
    } else {
        format!("Connection problem with the engine: {e}")
    }
}

pub type Result<T> = std::result::Result<T, Error>;
