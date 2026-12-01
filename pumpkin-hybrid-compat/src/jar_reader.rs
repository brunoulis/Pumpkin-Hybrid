use std::{
    fs::{File, Metadata},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

/// Reads the Fabric descriptor for inventory and runtime validation.
pub fn read_fabric_metadata<T: serde::de::DeserializeOwned>(
    archive: &mut zip::ZipArchive<impl Read + Seek>,
) -> crate::Result<T> {
    const LIMIT: u64 = 128 * 1024;
    let entry = archive.by_name("fabric.mod.json")?;
    let mut bytes = Vec::new();
    entry.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("fabric.mod.json excede 128 KiB".into());
    }
    let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    serde_json::from_slice(&escape_string_controls(json))
        .map_err(|error| format!("fabric.mod.json: {error}").into())
}

/// Fabric Loader's Gson `JsonReader` keeps raw control characters inside strings; serde rejects them.
fn escape_string_controls(json: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(json.len());
    let (mut in_string, mut escaped) = (false, false);
    for &byte in json {
        if in_string && !escaped && byte < 0x20 {
            out.extend_from_slice(format!("\\u{byte:04x}").as_bytes());
            continue;
        }
        out.push(byte);
        if escaped {
            escaped = false;
        } else if in_string && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            in_string = !in_string;
        }
    }
    out
}

/// Buffered JAR reads that retain read-ahead across seeks within the buffer.
pub struct JarReader {
    reader: BufReader<File>,
    position: Option<u64>,
}

impl JarReader {
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            reader: BufReader::new(File::open(path)?),
            position: Some(0),
        })
    }

    pub(crate) fn metadata(&self) -> io::Result<Metadata> {
        self.reader.get_ref().metadata()
    }
}

impl Read for JarReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.reader.read(buffer)?;
        self.position = self
            .position
            .and_then(|position| position.checked_add(read as u64));
        Ok(read)
    }
}

impl Seek for JarReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        if let Some(position) = self.position {
            let target = match from {
                SeekFrom::Start(target) => Some(target),
                SeekFrom::Current(offset) => position.checked_add_signed(offset),
                SeekFrom::End(_) => None,
            };
            if let Some(target) = target
                && let Ok(offset) = i64::try_from(i128::from(target) - i128::from(position))
            {
                if offset != 0 {
                    self.position = None;
                    self.reader.seek_relative(offset)?;
                    self.position = Some(target);
                }
                return Ok(target);
            }
        }
        self.position = None;
        let position = self.reader.seek(from)?;
        self.position = Some(position);
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn keeps_raw_newlines_in_descriptor_strings() {
        let escaped = super::escape_string_controls(b"{\"d\": \"a\n\\\"b\tc\"}\n");
        let value: serde_json::Value = serde_json::from_slice(&escaped).unwrap();
        assert_eq!(value["d"], "a\n\"b\tc");
    }

    #[test]
    fn short_absolute_and_relative_seeks_reuse_read_ahead() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"0123456789").unwrap();
        let mut reader = JarReader::open(file.path()).unwrap();
        let mut bytes = [0; 2];
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(reader.seek(SeekFrom::Start(5)).unwrap(), 5);
        assert_eq!(reader.reader.buffer(), b"56789");
        assert_eq!(reader.seek(SeekFrom::Current(-4)).unwrap(), 1);
        assert_eq!(reader.reader.buffer(), b"123456789");
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"12");
        assert!(reader.seek(SeekFrom::Current(-4)).is_err());
        assert_eq!(reader.stream_position().unwrap(), 3);
    }

    #[test]
    fn seeks_outside_the_buffer_preserve_file_offsets_and_eof() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let contents: Vec<_> = (0u32..32_768).map(|offset| (offset % 251) as u8).collect();
        file.write_all(&contents).unwrap();
        let mut reader = JarReader::open(file.path()).unwrap();
        let mut expected = File::open(file.path()).unwrap();
        for seek in [
            SeekFrom::Start(3),
            SeekFrom::Start(16_383),
            SeekFrom::Current(-12_000),
            SeekFrom::End(5),
            SeekFrom::Current(5),
            SeekFrom::End(-8),
            SeekFrom::Start(0),
        ] {
            assert_eq!(reader.seek(seek).unwrap(), expected.seek(seek).unwrap());
            let mut actual_bytes = [0; 16];
            let mut expected_bytes = [0; 16];
            let actual_len = reader.read(&mut actual_bytes).unwrap();
            let expected_len = expected.read(&mut expected_bytes).unwrap();
            assert_eq!(&actual_bytes[..actual_len], &expected_bytes[..expected_len]);
            assert_eq!(
                reader.stream_position().unwrap(),
                expected.stream_position().unwrap()
            );
        }
    }

    #[test]
    fn seek_to_current_position_keeps_buffered_reads_and_preserves_offsets() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"0123456789").unwrap();
        let mut reader = JarReader::open(file.path()).unwrap();
        let mut bytes = [0; 2];
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"01");
        assert_eq!(reader.stream_position().unwrap(), 2);
        reader.seek(SeekFrom::Start(2)).unwrap();
        assert_eq!(reader.reader.buffer(), b"23456789");
        reader.seek(SeekFrom::Current(3)).unwrap();
        assert_eq!(reader.stream_position().unwrap(), 5);
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"56");
        reader.seek(SeekFrom::End(-2)).unwrap();
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"89");
        assert!(reader.seek(SeekFrom::Start(u64::MAX)).is_err());
        assert_eq!(reader.stream_position().unwrap(), 10);
        reader.rewind().unwrap();
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"01");
    }
}

/// The mod ids Fabric Loader loads from `folder`: each JAR's `id` and `provides`, those of its
/// nested JARs, and the loader's built-in mods.
pub fn fabric_mod_ids(folder: &std::path::Path) -> std::collections::BTreeSet<String> {
    fn collect(bytes: &[u8], ids: &mut std::collections::BTreeSet<String>) {
        let Ok(mut jar) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
            return;
        };
        let mut metadata = String::new();
        let Ok(value) = jar
            .by_name("fabric.mod.json")
            .map_err(drop)
            .and_then(|mut entry| entry.read_to_string(&mut metadata).map_err(drop))
            .and_then(|_| serde_json::from_str::<serde_json::Value>(&metadata).map_err(drop))
        else {
            return;
        };
        ids.extend(value["id"].as_str().map(str::to_owned));
        ids.extend(
            value["provides"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str().map(str::to_owned)),
        );
        for nested in value["jars"].as_array().into_iter().flatten() {
            let mut inner = Vec::new();
            if let Some(file) = nested["file"].as_str()
                && let Ok(mut entry) = jar.by_name(file)
                && entry.read_to_end(&mut inner).is_ok()
            {
                collect(&inner, ids);
            }
        }
    }
    let mut ids: std::collections::BTreeSet<String> = ["minecraft", "java", "fabricloader"]
        .map(str::to_owned)
        .into();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "jar")
            && let Ok(bytes) = std::fs::read(entry.path())
        {
            collect(&bytes, &mut ids);
        }
    }
    ids
}

/// The `en_us` names a JAR's `assets/<namespace>/lang/en_us.json` files give, as key and text.
pub fn en_us_translations(jar: &Path) -> crate::Result<Vec<(String, String)>> {
    const LIMIT: u64 = 1 << 20;
    let mut archive = zip::ZipArchive::new(JarReader::open(jar)?)?;
    let names: Vec<String> = archive
        .file_names()
        .filter(|name| {
            name.strip_prefix("assets/")
                .and_then(|rest| rest.split_once('/'))
                .is_some_and(|(_, rest)| rest == "lang/en_us.json")
        })
        .map(str::to_owned)
        .collect();
    let mut translations = Vec::new();
    for name in names {
        let mut bytes = Vec::new();
        archive.by_name(&name)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(format!("{name} excede 1 MiB").into());
        }
        let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let map: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_slice(json).map_err(|error| format!("{name}: {error}"))?;
        translations.extend(
            map.into_iter()
                .filter_map(|(key, value)| Some((key, value.as_str()?.to_owned()))),
        );
    }
    Ok(translations)
}
