//! 表示言語。実際に使う言語はここだけで決める(Issue #782)。

use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum UiLocale {
    // 値はそのまま i18next の言語コードになる(`zh-Hans` のような形を崩さないよう、個別に指定する)。
    #[serde(rename = "ja")]
    Ja,
}

impl UiLocale {
    /// 言語タグ(`ja` など)。
    pub fn tag(self) -> &'static str {
        match self {
            Self::Ja => "ja",
        }
    }

    /// `ja-JP` や `ja_JP.UTF-8` の言語部分を、対応している言語と照合する。
    pub fn from_tag(tag: &str) -> Option<Self> {
        let language = tag.split(['-', '_', '.']).next()?;
        language.eq_ignore_ascii_case("ja").then_some(Self::Ja)
    }

    /// `setting` は `UiPrefs.ui_language`。`auto` や未知の値は OS の言語、それも対応外なら日本語。
    pub fn resolve(setting: &str, os: Option<&str>) -> Self {
        Self::from_tag(setting)
            .or_else(|| os.and_then(Self::from_tag))
            .unwrap_or(Self::Ja)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_falls_back_to_japanese() {
        for os in [
            Some("ja-JP"),
            Some("ja_JP.UTF-8"),
            Some("en-US"),
            Some("C"),
            Some(""),
            None,
        ] {
            assert_eq!(UiLocale::resolve("auto", os), UiLocale::Ja, "{os:?}");
        }
    }

    #[test]
    fn resolve_treats_unknown_setting_as_auto() {
        assert_eq!(UiLocale::resolve("fr", Some("en-US")), UiLocale::Ja);
        assert_eq!(UiLocale::resolve("ja", Some("en-US")), UiLocale::Ja);
    }

    #[test]
    fn from_tag_reads_the_language_subtag_only() {
        assert_eq!(UiLocale::from_tag("JA-jp"), Some(UiLocale::Ja));
        assert_eq!(UiLocale::from_tag("jav"), None);
        assert_eq!(UiLocale::from_tag("auto"), None);
    }

    #[test]
    fn serializes_as_the_i18next_language_code() {
        assert_eq!(serde_json::to_value(UiLocale::Ja).unwrap(), "ja");
        assert_eq!(UiLocale::Ja.tag(), "ja");
    }
}
