//! SHA-256 of texts and files, written in hexadecimal.

use std::io::Read;

use sha2::{Digest, Sha256};

pub fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Adds the rest of `source` to `hasher`, a piece at a time. Returns how many bytes there were.
pub fn feed(source: &mut impl Read, hasher: &mut Sha256) -> std::io::Result<u64> {
    let mut buf = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let n = match source.read(&mut buf) {
            Ok(0) => return Ok(total),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buf[..n]);
        total += n as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hash() {
        let mut hasher = Sha256::new();
        assert_eq!(feed(&mut "abc".as_bytes(), &mut hasher).unwrap(), 3);
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(hex(hasher.finalize()), expected);
        assert_eq!(hex(Sha256::digest("abc")), expected);
    }
}
