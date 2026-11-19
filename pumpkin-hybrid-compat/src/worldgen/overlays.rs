use crate::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

// Server data format in version.json from the Minecraft 26.3 server.
const SERVER_FORMAT: (u32, u32) = (121, 0);
// Last server data format accepted by the legacy major-only overlay syntax.
const LAST_LEGACY_FORMAT: u32 = 81;
type PackVersion = (u32, u32);

#[derive(Deserialize)]
struct Overlays {
    entries: Vec<Overlay>,
}

#[derive(Deserialize)]
struct Overlay {
    directory: String,
    min_format: Option<Format>,
    max_format: Option<Format>,
    formats: Option<LegacyRange>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Format {
    Major(u32),
    Parts(Vec<u32>),
}

impl Format {
    fn boundary(&self, default_minor: u32) -> Option<PackVersion> {
        match self {
            Self::Major(major) => Some((*major, default_minor)),
            Self::Parts(parts)
                if parts.len() <= 256 && parts.iter().all(|&part| part <= i32::MAX as u32) =>
            {
                Some((
                    *parts.first()?,
                    parts.get(1).copied().unwrap_or(default_minor),
                ))
            }
            _ => None,
        }
        .filter(|&(major, minor)| major <= i32::MAX as u32 && minor <= i32::MAX as u32)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LegacyRange {
    Exact(u32),
    Bounds([u32; 2]),
    Named {
        min_inclusive: u32,
        max_inclusive: u32,
    },
}

impl LegacyRange {
    fn bounds(&self) -> Option<(u32, u32)> {
        let (min, max) = match *self {
            Self::Exact(value) => (value, value),
            Self::Bounds([min, max]) => (min, max),
            Self::Named {
                min_inclusive,
                max_inclusive,
            } => (min_inclusive, max_inclusive),
        };
        (min <= max && max <= i32::MAX as u32).then_some((min, max))
    }
}

pub(super) fn active_directories(pack: &Value) -> Result<BTreeMap<String, usize>> {
    let Some(overlays) = pack.get("overlays") else {
        return Ok(BTreeMap::new());
    };
    let overlays: Overlays = serde_json::from_value(overlays.clone())
        .map_err(|error| format!("pack.mcmeta: overlays: {error}"))?;
    // Legacy clients need every entry to expose the major-only range if any entry targets them.
    let requires_legacy = overlays.entries.iter().any(|entry| {
        entry
            .min_format
            .as_ref()
            .and_then(|min| min.boundary(0))
            .is_some_and(|(min, _)| min <= LAST_LEGACY_FORMAT)
            || entry
                .formats
                .as_ref()
                .and_then(LegacyRange::bounds)
                .is_some_and(|(min, _)| min <= LAST_LEGACY_FORMAT)
    });
    let mut active = BTreeMap::new();
    for (index, entry) in overlays.entries.into_iter().enumerate() {
        let directory = entry.directory;
        if directory.is_empty()
            || matches!(directory.as_str(), "." | "..")
            || !directory
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
        {
            return Err(format!("pack.mcmeta: directorio overlay inválido {directory:?}").into());
        }

        let invalid =
            || format!("pack.mcmeta: rango de formato inválido para overlay {directory:?}");
        let legacy = entry
            .formats
            .as_ref()
            .map(|range| range.bounds().ok_or_else(&invalid))
            .transpose()?;
        match (entry.min_format, entry.max_format, legacy) {
            (Some(min), Some(max), legacy) => {
                let min = min.boundary(0).ok_or_else(&invalid)?;
                let max = max.boundary(i32::MAX as u32).ok_or_else(&invalid)?;
                let valid_legacy = match legacy {
                    Some((start, end)) if requires_legacy => {
                        start == min.0 && (end == max.0 || end == LAST_LEGACY_FORMAT)
                    }
                    None => !requires_legacy,
                    _ => false,
                };
                if min > max || !valid_legacy {
                    return Err(invalid().into());
                }
                if min <= SERVER_FORMAT && SERVER_FORMAT <= max {
                    active.insert(directory, index + 1);
                }
            }
            (None, None, Some((_, max))) if max <= LAST_LEGACY_FORMAT => {}
            (None, None, None) => {}
            _ => return Err(invalid().into()),
        }
    }
    Ok(active)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_legacy_entries_alongside_current_version_ranges() {
        let pack = |entries| json!({ "overlays": { "entries": entries } });
        assert!(active_directories(&pack(json!([]))).unwrap().is_empty());
        let old = json!({ "directory": "legacy", "formats": [20, 81] });
        let current = json!({
            "directory": "current", "min_format": [121, 0], "max_format": 121, "formats": 121
        });
        let future = json!({
            "directory": "future", "min_format": [121, 1], "max_format": 121, "formats": 121
        });
        assert_eq!(
            active_directories(&pack(json!([&old, &current, &future]))).unwrap(),
            BTreeMap::from([("current".to_owned(), 2)]),
        );
        for entries in [
            json!([&old, {"directory":"missing_legacy","min_format":121,"max_format":121}]),
            json!([{"directory":"partial","max_format":121}]),
            json!([{"directory":"reversed","min_format":122,"max_format":121}]),
            json!([{"directory":"../outside","min_format":121,"max_format":121}]),
        ] {
            assert!(active_directories(&pack(entries)).is_err());
        }
    }
}
