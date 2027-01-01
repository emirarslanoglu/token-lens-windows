/// A stable 64-bit FNV-1a hash. Identifiers, paths and folders are only kept
/// in this form, so the index holds no names.
#[derive(Clone, Copy)]
pub struct Hash(u64);

impl Hash {
    pub fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    /// Adds one part. The separator keeps ("ab", "c") and ("a", "bc") apart.
    pub fn with(mut self, part: impl AsRef<[u8]>) -> Self {
        for byte in part.as_ref().iter().chain(&[0xff]) {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
        self
    }

    /// SQLite integers are signed.
    pub fn finish(self) -> i64 {
        self.0 as i64
    }
}

pub fn hash(part: impl AsRef<[u8]>) -> i64 {
    Hash::new().with(part).finish()
}

/// Windows ignores case, and tools write both kinds of slashes.
pub fn folder_key(folder: impl AsRef<str>) -> i64 {
    let folder = folder.as_ref().replace('/', "\\").to_lowercase();
    hash(folder.trim_end_matches('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_the_same_between_versions() {
        // The index on disk depends on these values.
        assert_eq!(hash("") as u64, 0xaf64_724c_8602_eb6e);
        assert_eq!(hash("a") as u64, 0x089b_c907_b544_c769);
    }

    #[test]
    fn keeps_parts_apart() {
        let one = Hash::new().with("ab").with("c").finish();
        let other = Hash::new().with("a").with("bc").finish();
        assert_ne!(one, other);
    }

    #[test]
    fn folders_are_compared_the_windows_way() {
        assert_eq!(folder_key(r"C:\Work\App"), folder_key("c:/work/app/"));
        assert_ne!(folder_key(r"C:\Work\App"), folder_key(r"C:\Work\App2"));
    }
}
