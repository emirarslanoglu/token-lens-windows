use std::ops::AddAssign;

/// Tokens of one or many responses. The kinds never overlap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    /// Input that was neither read from nor written to a cache.
    pub input: u64,
    pub cache_read: u64,
    /// Cache writes at the lower price: five minutes for Claude.
    pub cache_write_short: u64,
    /// Cache writes at the higher price: one hour for Claude.
    pub cache_write_long: u64,
    /// Output, including reasoning.
    pub output: u64,
}

impl Tokens {
    /// Everything that was sent to the model. Long context prices depend on it.
    pub fn prompt(&self) -> u64 {
        self.input + self.cache_read + self.cache_write_short + self.cache_write_long
    }

    pub fn total(&self) -> u64 {
        self.prompt() + self.output
    }
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, other: Self) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write_short += other.cache_write_short;
        self.cache_write_long += other.cache_write_long;
        self.output += other.output;
    }
}
