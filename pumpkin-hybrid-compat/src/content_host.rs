//! Version of the contract between the launcher and the standalone content host.

pub const INFO_ARG: &str = "--content-host-info";

/// Bump when the launcher arguments or the host's persistent content contract change.
pub const CONTRACT: u32 = 28;
pub const MINECRAFT: &str = "26.3";
pub const JAVA_PROTOCOL: i32 = 777;

pub fn identity(minecraft: impl std::fmt::Display, java_protocol: i32) -> String {
    format!("pumpkin-hybrid-content-host {CONTRACT} {minecraft} {java_protocol}")
}
