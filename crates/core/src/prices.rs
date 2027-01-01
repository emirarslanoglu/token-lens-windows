use serde::Deserialize;

use crate::record::Tokens;

/// Prices at which the providers sell their models through an API. What a
/// person pays for a subscription is something else.
pub struct Prices(Vec<Entry>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(dead_code)]
    checked: String,
    #[allow(dead_code)]
    unit: String,
    prices: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    model: String,
    #[allow(dead_code)]
    source: String,
    /// First day of this price, UTC. Without it: since always.
    #[serde(default, deserialize_with = "day")]
    from: Option<i64>,
    /// Factor for the faster mode, if the provider has a price for it.
    fast: Option<f64>,
    #[serde(flatten)]
    usual: Rates,
    long_context: Option<LongContext>,
}

#[derive(Deserialize)]
struct LongContext {
    /// The prices apply to the whole request above this many prompt tokens.
    above: u64,
    #[serde(flatten)]
    rates: Rates,
}

/// US dollars per million tokens.
#[derive(Clone, Copy, Deserialize)]
struct Rates {
    input: f64,
    output: f64,
    cache_read: Option<f64>,
    cache_write_short: Option<f64>,
    cache_write_long: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Price {
    Dollars(f64),
    /// Never shown as free.
    Unknown,
}

impl Default for Prices {
    fn default() -> Self {
        Self::parse(include_str!("prices.json")).expect("prices.json is checked by a test")
    }
}

impl Prices {
    fn parse(json: &str) -> serde_json::Result<Self> {
        serde_json::from_str::<File>(json).map(|file| Self(file.prices))
    }

    /// What this one response would have cost.
    pub fn price(&self, model: &str, time: i64, fast: bool, tokens: &Tokens) -> Price {
        let Some(entry) = self.entry(model, time) else {
            return Price::Unknown;
        };
        let factor = match (fast, entry.fast) {
            (false, _) => 1.0,
            (true, Some(factor)) => factor,
            (true, None) => return Price::Unknown,
        };
        let rates = match &entry.long_context {
            Some(long) if tokens.prompt() > long.above => long.rates,
            _ => entry.usual,
        };
        // Without a price of their own, cached tokens are ordinary input.
        let parts = [
            (tokens.input, rates.input),
            (tokens.output, rates.output),
            (tokens.cache_read, rates.cache_read.unwrap_or(rates.input)),
            (
                tokens.cache_write_short,
                rates.cache_write_short.unwrap_or(rates.input),
            ),
            (
                tokens.cache_write_long,
                rates.cache_write_long.unwrap_or(rates.input),
            ),
        ];
        let sum: f64 = parts.iter().map(|(count, rate)| *count as f64 * rate).sum();
        Price::Dollars(sum * factor / 1e6)
    }

    fn entry(&self, model: &str, time: i64) -> Option<&Entry> {
        let find = |name: &str| {
            self.0
                .iter()
                .filter(|entry| entry.model == name && entry.from.is_none_or(|from| from <= time))
                .max_by_key(|entry| entry.from)
        };
        find(model).or_else(|| find(base_name(model)))
    }
}

/// Without a release date or an effort level at the end. Nothing else is
/// guessed: a new model has no price until someone adds it.
fn base_name(model: &str) -> &str {
    let Some((name, end)) = model.rsplit_once('-') else {
        return model;
    };
    let date = end.len() == 8 && end.starts_with("20") && end.bytes().all(|c| c.is_ascii_digit());
    if date || matches!(end, "low" | "medium" | "high") {
        name
    } else {
        model
    }
}

fn day<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<i64>, D::Error> {
    let text = String::deserialize(value)?;
    let day = text
        .parse::<chrono::NaiveDate>()
        .map_err(serde::de::Error::custom)?;
    Ok(Some(
        day.and_time(chrono::NaiveTime::MIN).and_utc().timestamp(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 1_798_804_800; // 2027-01-01 12:00 UTC

    fn dollars(model: &str, time: i64, tokens: Tokens) -> f64 {
        match Prices::default().price(model, time, false, &tokens) {
            Price::Dollars(dollars) => (dollars * 1e6).round() / 1e6,
            Price::Unknown => panic!("{model} has no price"),
        }
    }

    fn million() -> Tokens {
        Tokens {
            output: 1_000_000,
            ..Default::default()
        }
    }

    #[test]
    fn every_entry_has_an_official_source_and_sensible_rates() {
        for entry in Prices::default().0 {
            let official = [
                "platform.claude.com",
                "developers.openai.com",
                "ai.google.dev",
            ];
            assert!(
                official.iter().any(|host| entry.source.contains(host)),
                "{}",
                entry.model
            );
            let rates = entry.usual;
            assert!(
                rates.input > 0.0 && rates.output > rates.input,
                "{}",
                entry.model
            );
            assert!(
                rates.cache_read.is_none_or(|read| read < rates.input),
                "{}",
                entry.model
            );
            if let Some(long) = entry.long_context {
                assert!(long.rates.input > rates.input, "{}", entry.model);
            }
        }
    }

    #[test]
    fn a_model_has_one_price_at_a_time() {
        let mut seen = std::collections::HashSet::new();
        for entry in Prices::default().0 {
            assert!(
                seen.insert((entry.model.clone(), entry.from)),
                "{}",
                entry.model
            );
        }
    }

    #[test]
    fn both_kinds_of_cache_writes_have_their_price() {
        let tokens = Tokens {
            input: 1_000_000,
            cache_read: 1_000_000,
            cache_write_short: 1_000_000,
            cache_write_long: 1_000_000,
            output: 1_000_000,
        };
        assert_eq!(
            dollars("claude-opus-5-6", DAY, tokens),
            4.0 + 0.2 + 5.0 + 8.0 + 20.0
        );
    }

    #[test]
    fn a_long_prompt_raises_the_price_of_the_whole_request() {
        let prompt = |cache_read| Tokens {
            cache_read,
            output: 1_000_000,
            ..Default::default()
        };
        assert_eq!(dollars("gpt-6.2-sol", DAY, prompt(272_000)), 10.0272);
        assert_eq!(dollars("gpt-6.2-sol", DAY, prompt(272_001)), 15.0544);
        assert_eq!(dollars("claude-haiku-5-5", DAY, prompt(100_001)), 2.505);
    }

    #[test]
    fn a_price_can_change_on_a_day() {
        let new_year = 1_798_761_600;
        assert_eq!(dollars("gemini-3.8-flash", new_year - 1, million()), 3.75);
        assert_eq!(dollars("gemini-3.8-flash", new_year, million()), 7.5);
    }

    #[test]
    fn dates_and_effort_in_a_name_are_ignored() {
        assert_eq!(dollars("claude-haiku-4-5-20251001", DAY, million()), 5.0);
        assert_eq!(dollars("gemini-3.8-flash-low", DAY, million()), 7.5);
    }

    #[test]
    fn an_unknown_model_or_mode_is_not_free() {
        let prices = Prices::default();
        for (model, fast) in [("claude-opus-9", false), ("", false), ("gpt-6.2-sol", true)] {
            assert_eq!(prices.price(model, DAY, fast, &million()), Price::Unknown);
        }
        let fast = prices.price("claude-opus-5-6", DAY, true, &million());
        assert_eq!(fast, Price::Dollars(40.0));
    }
}
