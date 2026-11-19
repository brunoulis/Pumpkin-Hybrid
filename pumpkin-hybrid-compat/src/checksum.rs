use sha2::{Digest, Sha256};
use std::{
    fmt::Write,
    io::{self, Read},
};

pub fn digest(mut source: impl Read) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 32 * 1024];
    loop {
        match source.read(&mut buffer) {
            Ok(0) => return Ok(digest_hex(hash)),
            Ok(size) => hash.update(&buffer[..size]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn digest_hex(hash: Sha256) -> String {
    let mut output = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(output, "{byte:02x}").expect("writing to String cannot fail");
    }
    output
}
