//! Numbers the way people read them.

/// 950, 12.3K, 4.56M, 1.2B
pub fn tokens(count: u64) -> String {
    const UNITS: [(u64, &str); 3] = [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")];
    for (size, unit) in UNITS {
        // 999,950 would be written as 1000.0K
        if count as f64 >= size as f64 * 0.99995 {
            return format!("{:.1}{unit}", count as f64 / size as f64);
        }
    }
    count.to_string()
}

pub fn dollars(amount: f64) -> String {
    if amount > 0.0 && amount < 0.01 {
        return "<$0.01".into();
    }
    format!("${amount:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_large_numbers() {
        let cases = [(0, "0"), (999, "999"), (1_000, "1.0K"), (12_340, "12.3K")];
        for (count, text) in cases {
            assert_eq!(tokens(count), text);
        }
        assert_eq!(tokens(999_999), "1.0M");
        assert_eq!(tokens(1_234_000_000), "1.2B");
    }

    #[test]
    fn a_small_cost_is_not_nothing() {
        assert_eq!(dollars(0.0), "$0.00");
        assert_eq!(dollars(0.004), "<$0.01");
        assert_eq!(dollars(12.345), "$12.35");
    }
}
