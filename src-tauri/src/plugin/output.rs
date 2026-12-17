//! 操作の戻り値の検証(Issue #559)。権限の無い項目が 1 つでもあれば、何も適用しない。

use super::manifest::{ActionTarget, PluginPermission};
use serde::{Deserialize, Serialize};
use specta::Type;

const MAX_MESSAGE_CHARS: usize = 500;
const MAX_URL_CHARS: usize = 2048;
const MAX_BYTES: usize = 64 * 1024;

/// 投稿欄の置き換え。無い項目は変えない。`cw` の空文字は CW を外す。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ComposeText {
    pub text: Option<String>,
    pub cw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum OutputProblem {
    Invalid,
    Permission { field: String },
    TooLong { field: String },
    Url,
    NotCompose,
}

#[derive(Debug, Default, PartialEq)]
pub struct Output {
    pub message: Option<String>,
    pub clipboard: Option<String>,
    pub open_url: Option<String>,
    pub compose: Option<ComposeText>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raw {
    message: Option<String>,
    clipboard: Option<String>,
    open_url: Option<String>,
    compose: Option<ComposeText>,
}

pub fn parse(
    json: &str,
    permissions: &[PluginPermission],
    target: ActionTarget,
) -> Result<Output, OutputProblem> {
    // 配列は、serde が構造体として読めてしまうので、先にオブジェクトだけにする。
    let map: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json).map_err(|_| OutputProblem::Invalid)?;
    let raw: Raw = serde_json::from_value(serde_json::Value::Object(map))
        .map_err(|_| OutputProblem::Invalid)?;
    let need = |used: bool, p: PluginPermission, field: &str| {
        if used && !permissions.contains(&p) {
            Err(OutputProblem::Permission {
                field: field.into(),
            })
        } else {
            Ok(())
        }
    };
    need(
        raw.clipboard.is_some(),
        PluginPermission::ClipboardWrite,
        "clipboard",
    )?;
    need(raw.open_url.is_some(), PluginPermission::UrlOpen, "openUrl")?;
    if raw.compose.is_some() && target != ActionTarget::Compose {
        return Err(OutputProblem::NotCompose);
    }
    let fits = |ok: bool, field: &str| {
        if ok {
            Ok(())
        } else {
            Err(OutputProblem::TooLong {
                field: field.into(),
            })
        }
    };
    if let Some(m) = &raw.message {
        fits(m.chars().count() <= MAX_MESSAGE_CHARS, "message")?;
    }
    if let Some(c) = &raw.clipboard {
        fits(c.len() <= MAX_BYTES, "clipboard")?;
    }
    if let Some(c) = &raw.compose {
        let len = |s: &Option<String>| s.as_ref().map_or(0, String::len);
        fits(len(&c.text) + len(&c.cw) <= MAX_BYTES, "compose")?;
    }
    let open_url = match raw.open_url {
        Some(url) => {
            fits(url.chars().count() <= MAX_URL_CHARS, "openUrl")?;
            let parsed = reqwest::Url::parse(&url).map_err(|_| OutputProblem::Url)?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(OutputProblem::Url);
            }
            // 解析し直した形を見せて、それを開く(見た目と行き先を一致させる)。
            Some(parsed.to_string())
        }
        None => None,
    };
    Ok(Output {
        message: raw.message,
        clipboard: raw.clipboard,
        open_url,
        compose: raw.compose,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ALL: &[PluginPermission] = &[PluginPermission::ClipboardWrite, PluginPermission::UrlOpen];

    fn run(v: serde_json::Value) -> Result<Output, OutputProblem> {
        parse(&v.to_string(), ALL, ActionTarget::Compose)
    }

    #[test]
    fn reads_each_field() {
        let o = run(json!({
            "message": "m", "clipboard": "c", "openUrl": "https://example.com/a",
            "compose": { "text": "t", "cw": "" }, "other": 1
        }))
        .unwrap();
        assert_eq!(o.message.as_deref(), Some("m"));
        assert_eq!(o.clipboard.as_deref(), Some("c"));
        assert_eq!(o.open_url.as_deref(), Some("https://example.com/a"));
        assert_eq!(
            o.compose,
            Some(ComposeText {
                text: Some("t".into()),
                cw: Some("".into())
            })
        );
        assert_eq!(run(json!({})).unwrap(), Output::default());
    }

    #[test]
    fn rejects_the_whole_result_without_the_permission() {
        for (field, v) in [
            ("clipboard", json!({ "message": "m", "clipboard": "c" })),
            ("openUrl", json!({ "openUrl": "https://example.com" })),
        ] {
            assert_eq!(
                parse(&v.to_string(), &[], ActionTarget::Note),
                Err(OutputProblem::Permission {
                    field: field.into()
                })
            );
        }
        assert_eq!(
            parse(r#"{"compose":{"text":"t"}}"#, ALL, ActionTarget::Note),
            Err(OutputProblem::NotCompose)
        );
    }

    #[test]
    fn enforces_the_sizes() {
        let too_long = |field: &str| {
            Err(OutputProblem::TooLong {
                field: field.into(),
            })
        };
        assert!(run(json!({ "message": "あ".repeat(500) })).is_ok());
        assert_eq!(
            run(json!({ "message": "あ".repeat(501) })),
            too_long("message")
        );
        assert_eq!(
            run(json!({ "clipboard": "x".repeat(65537) })),
            too_long("clipboard")
        );
        assert_eq!(
            run(json!({ "compose": { "text": "x".repeat(65537) } })),
            too_long("compose")
        );
        assert_eq!(
            run(json!({ "openUrl": format!("https://e.com/{}", "a".repeat(2048)) })),
            too_long("openUrl")
        );
    }

    #[test]
    fn opens_only_http_urls_in_their_parsed_form() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "example.com",
            "data:,x",
        ] {
            assert_eq!(
                run(json!({ "openUrl": url })),
                Err(OutputProblem::Url),
                "{url}"
            );
        }
        // 似た文字のホスト名は punycode になる。
        let o = run(json!({ "openUrl": "https://\u{0430}pple.com/" })).unwrap();
        assert_eq!(o.open_url.as_deref(), Some("https://xn--pple-43d.com/"));
        let o = run(json!({ "openUrl": "https://e.com/a\u{202e}b" })).unwrap();
        assert!(o.open_url.unwrap().is_ascii());
    }

    #[test]
    fn rejects_shapes_that_are_not_objects() {
        for bad in [
            r#""s""#,
            "1",
            "[]",
            r#"{"message":1}"#,
            r#"{"compose":"x"}"#,
        ] {
            assert_eq!(
                parse(bad, ALL, ActionTarget::Note),
                Err(OutputProblem::Invalid),
                "{bad}"
            );
        }
    }
}
