use std::{
    fs::{File, Metadata},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

/// Buffered JAR reads that retain read-ahead across seeks to the current offset.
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
        if let Some(position) = self.position
            && (matches!(from, SeekFrom::Current(0))
                || matches!(from, SeekFrom::Start(target) if target == position))
        {
            // The ZIP reader queries the offset and seeks back to it per directory entry.
            return Ok(position);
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
