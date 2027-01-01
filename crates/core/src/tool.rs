use std::ffi::OsString;
use std::path::PathBuf;

/// An AI coding tool whose usage Token Lens can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    ClaudeCode,
    Codex,
    Antigravity,
}

impl Tool {
    pub const ALL: [Self; 3] = [Self::ClaudeCode, Self::Codex, Self::Antigravity];

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
        }
    }

    /// The folder the tool keeps its data in. `variable` looks up an
    /// environment variable: pass `std::env::var_os`, or a closure in tests.
    pub fn folder(self, variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        let set = |name| variable(name).filter(|value| !value.is_empty());
        let (own, default) = match self {
            Self::ClaudeCode => (Some("CLAUDE_CONFIG_DIR"), ".claude"),
            Self::Codex => (Some("CODEX_HOME"), ".codex"),
            Self::Antigravity => (None, ".gemini"),
        };
        own.and_then(set)
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(set("USERPROFILE")?).join(default)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with<'a>(values: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            let found = values.iter().find(|(key, _)| *key == name)?;
            Some(OsString::from(found.1))
        }
    }

    #[test]
    fn folders_are_below_the_home_folder() {
        for (tool, folder) in Tool::ALL.into_iter().zip([".claude", ".codex", ".gemini"]) {
            let found = tool.folder(with(&[("USERPROFILE", "home")]));
            assert_eq!(found, Some(PathBuf::from("home").join(folder)));
        }
    }

    #[test]
    fn a_folder_set_for_the_tool_wins() {
        let set = [("USERPROFILE", "home"), ("CODEX_HOME", "other")];
        assert_eq!(Tool::Codex.folder(with(&set)), Some("other".into()));
    }

    #[test]
    fn an_empty_setting_counts_as_not_set() {
        let set = [("USERPROFILE", "home"), ("CLAUDE_CONFIG_DIR", "")];
        let found = Tool::ClaudeCode.folder(with(&set));
        assert_eq!(found, Some(PathBuf::from("home").join(".claude")));
    }

    #[test]
    fn without_a_home_folder_there_is_no_folder() {
        assert_eq!(Tool::ClaudeCode.folder(with(&[])), None);
    }
}
