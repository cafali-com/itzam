use log::LevelFilter;
use std::path::PathBuf;

/// Parse user-configured operational log level.
/// Itzam strictly logs operational diagnostics only — user text is NEVER logged.
pub fn parse_log_level(level: &str) -> LevelFilter {
    match level.to_ascii_lowercase().as_str() {
        "error" => LevelFilter::Error,
        "warn" | "warning" => LevelFilter::Warn,
        "debug" => LevelFilter::Debug,
        "trace" => LevelFilter::Trace,
        _ => LevelFilter::Info,
    }
}

pub fn default_log_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("itzam")
        .join("logs")
}
