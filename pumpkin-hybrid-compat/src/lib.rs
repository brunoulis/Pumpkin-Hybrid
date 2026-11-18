#[cfg(target_os = "linux")]
pub mod aot;

pub mod fabric_sync;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
