use std::ffi::OsString;

use serde_json::{Value, json};
use tokenlens_core::{
    Index, Prices, Problems, Tool, Total, default_index_path, start_of_day, sync, text,
};

pub struct Status {
    tools: Vec<ToolStatus>,
    damaged: bool,
}

struct ToolStatus {
    tool: Tool,
    /// Today, the last 30 days, all time.
    totals: [Total; 3],
    /// Tokens that only the tool's own list knows.
    without_details: u64,
    problems: Problems,
}

fn variable(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

pub fn read() -> Result<Status, String> {
    let path = default_index_path(variable).ok_or("LOCALAPPDATA is not set.")?;
    let mut index = Index::open(&path).map_err(|error| error.to_string())?;
    let prices = Prices::default();
    let now = chrono::Local::now();
    let periods = [start_of_day(&now, 0), start_of_day(&now, 29), i64::MIN];

    let mut tools = Vec::new();
    for tool in Tool::ALL {
        let Some(home) = tool.folder(variable) else {
            continue;
        };
        let mut one = || -> Result<_, Box<dyn std::error::Error>> {
            let problems = sync(&mut index, tool, &home)?;
            let mut totals = [Total::default(); 3];
            for (total, since) in totals.iter_mut().zip(periods) {
                *total = index.total(tool, since, &prices)?;
            }
            // A tool that was removed still has its history.
            if problems.is_none() && totals[2].responses == 0 {
                return Ok(None);
            }
            let without_details = match tool {
                Tool::Codex => index.codex_tokens_without_details()?,
                _ => 0,
            };
            let problems = problems.unwrap_or_default();
            Ok(Some(ToolStatus {
                tool,
                totals,
                without_details,
                problems,
            }))
        };
        tools.extend(one().map_err(|error| format!("The index can't be used: {error}"))?);
    }
    Ok(Status {
        tools,
        damaged: index.damaged.is_some(),
    })
}

impl Status {
    pub fn text(&self) -> String {
        if self.tools.is_empty() {
            return "No data from Claude Code, Codex or Antigravity was found.".into();
        }
        let mut lines = vec![row(
            "",
            ["Today", "Last 30 days", "All time"].map(String::from),
        )];
        for one in &self.tools {
            lines.push(row(one.tool.name(), one.totals.map(cell)));
        }
        let mut notes = Vec::new();
        if self.tools.iter().any(|one| one.totals[2].unpriced > 0) {
            notes
                .push("A ≥ or \"no price\" means that some models have no known API price.".into());
        }
        for one in &self.tools {
            let name = one.tool.name();
            if one.without_details > 0 {
                let tokens = text::tokens(one.without_details);
                notes.push(format!(
                    "{name} lists about {tokens} more tokens whose sessions are gone."
                ));
            }
            if one.problems.any() {
                let Problems { files, records } = one.problems;
                notes.push(format!(
                    "{name} may be too low: can't read everything (files: {files}, records: {records})."
                ));
            }
        }
        if self.damaged {
            notes.push("The index was damaged. A new one was made, the old file was kept.".into());
        }
        if !notes.is_empty() {
            lines.push(String::new());
            lines.append(&mut notes);
        }
        lines.join("\n")
    }

    pub fn json(&self) -> String {
        let tools: Vec<Value> = self
            .tools
            .iter()
            .map(|one| {
                let [today, month, all] = one.totals.map(total);
                json!({
                    "name": one.tool.name(),
                    "today": today,
                    "last30Days": month,
                    "allTime": all,
                    "tokensWithoutDetails": one.without_details,
                    "unreadableFiles": one.problems.files,
                    "unreadableRecords": one.problems.records,
                })
            })
            .collect();
        let value = json!({ "schemaVersion": 1, "tools": tools });
        serde_json::to_string_pretty(&value).expect("plain values")
    }
}

fn row(name: &str, cells: [String; 3]) -> String {
    let [today, month, all] = cells;
    format!("{name:<12}{today:>22}{month:>22}{all:>22}")
}

fn cell(total: Total) -> String {
    if total.responses == 0 {
        return "–".into();
    }
    let tokens = text::tokens(total.tokens.total());
    let cost = match total.unpriced {
        0 => text::dollars(total.cost),
        unpriced if unpriced == total.tokens.total() => "no price".into(),
        _ => format!("≥ {}", text::dollars(total.cost)),
    };
    format!("{tokens}  {cost}")
}

fn total(total: Total) -> Value {
    let tokens = total.tokens;
    json!({
        "responses": total.responses,
        "tokens": tokens.total(),
        "input": tokens.input,
        "cacheRead": tokens.cache_read,
        "cacheWriteShort": tokens.cache_write_short,
        "cacheWriteLong": tokens.cache_write_long,
        "output": tokens.output,
        "costUSD": (total.cost * 1e6).round() / 1e6,
        "unpricedTokens": total.unpriced,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokenlens_core::Tokens;

    fn some(output: u64, cost: f64, unpriced: u64) -> Total {
        let tokens = Tokens {
            output,
            ..Default::default()
        };
        Total {
            tokens,
            responses: 1,
            cost,
            unpriced,
        }
    }

    fn status(today: Total, problems: Problems) -> Status {
        let all = some(5_000_000, 12.0, 1000);
        let totals = [today, all, all];
        let one = ToolStatus {
            tool: Tool::Codex,
            totals,
            without_details: 70_000,
            problems,
        };
        Status {
            tools: vec![one],
            damaged: false,
        }
    }

    #[test]
    fn shows_what_is_uncertain() {
        let text = status(
            Total::default(),
            Problems {
                files: 1,
                records: 2,
            },
        )
        .text();
        assert!(text.contains("–"), "{text}");
        assert!(text.contains("5.0M  ≥ $12.00"), "{text}");
        assert!(text.contains("about 70.0K more tokens"), "{text}");
        assert!(
            text.contains("too low: can't read everything (files: 1, records: 2)"),
            "{text}"
        );
    }

    #[test]
    fn a_model_without_a_price_is_not_free() {
        let text = status(some(1000, 0.0, 1000), Problems::default()).text();
        assert!(text.contains("1.0K  no price"), "{text}");
        assert!(!text.contains("$0.00"), "{text}");
    }

    #[test]
    fn json_has_a_version_and_exact_numbers() {
        let json = status(some(1234, 0.5, 0), Problems::default()).json();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["schemaVersion"], 1);
        assert_eq!(value["tools"][0]["today"]["tokens"], 1234);
        assert_eq!(value["tools"][0]["today"]["costUSD"], 0.5);
    }
}
