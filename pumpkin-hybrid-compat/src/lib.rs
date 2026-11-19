#[cfg(target_os = "linux")]
pub mod aot;

pub mod checksum;
pub mod fabric_sync;

#[cfg(target_os = "linux")]
pub mod jar_reader;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
