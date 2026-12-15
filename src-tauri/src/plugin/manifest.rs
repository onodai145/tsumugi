//! プラグインのファイルの先頭にあるヘッダー(Issue #559)。コードは実行せずに読む。

use super::endpoints;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

pub const API_VERSION: u64 = 1;
pub const MAX_SOURCE_BYTES: usize = 256 * 1024;
const MAX_API: usize = 64;
const MAX_ACTIONS: usize = 16;
const MAX_NAME: usize = 64;
const MAX_VERSION: usize = 32;
const MAX_DESCRIPTION: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ActionTarget {
    Note,
    User,
    Compose,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PluginAction {
    pub id: String,
    pub on: ActionTarget,
    pub label: String,
}

/// 端末側の権限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum PluginPermission {
    #[serde(rename = "clipboard:write")]
    ClipboardWrite,
    #[serde(rename = "url:open")]
    UrlOpen,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub permissions: Vec<PluginPermission>,
    pub api: Vec<String>,
    pub actions: Vec<PluginAction>,
}

/// ヘッダーを受け付けない理由。画面が文にする。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HeaderProblem {
    TooLarge,
    /// `/* @tsumugi ... */` が先頭に無い
    Missing,
    Json {
        detail: String,
    },
    ApiVersion,
    Id,
    /// 文字列の項目が空、長すぎる、制御文字を含む
    Text {
        field: String,
    },
    Permission {
        name: String,
    },
    TooManyApi {
        max: u32,
    },
    Api {
        name: String,
    },
    TooManyActions {
        max: u32,
    },
    Action,
}

#[derive(Deserialize)]
struct RawHeader {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    api: Vec<String>,
    #[serde(default)]
    actions: Vec<RawAction>,
}

#[derive(Deserialize)]
struct RawAction {
    id: String,
    on: String,
    label: String,
}

pub fn parse(source: &str) -> Result<Manifest, HeaderProblem> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(HeaderProblem::TooLarge);
    }
    let rest = source
        .trim_start_matches('\u{feff}')
        .trim_start()
        .strip_prefix("/* @tsumugi")
        .ok_or(HeaderProblem::Missing)?;
    let json = &rest[..rest.find("*/").ok_or(HeaderProblem::Missing)?];
    let broken = |e: serde_json::Error| HeaderProblem::Json {
        detail: e.to_string(),
    };
    let value: Value = serde_json::from_str(json).map_err(broken)?;
    if value.get("apiVersion").and_then(Value::as_u64) != Some(API_VERSION) {
        return Err(HeaderProblem::ApiVersion);
    }
    let raw: RawHeader = serde_json::from_value(value).map_err(broken)?;

    if !valid_id(&raw.id) {
        return Err(HeaderProblem::Id);
    }
    check_text("name", &raw.name, MAX_NAME, true)?;
    check_text("version", &raw.version, MAX_VERSION, true)?;
    check_text("description", &raw.description, MAX_DESCRIPTION, false)?;
    check_text("author", &raw.author, MAX_NAME, false)?;

    let mut permissions = Vec::new();
    for name in raw.permissions {
        let p: PluginPermission =
            serde_json::from_value(Value::String(name.clone())).map_err(|_| {
                HeaderProblem::Permission {
                    name: shorten(&name),
                }
            })?;
        if !permissions.contains(&p) {
            permissions.push(p);
        }
    }

    if raw.api.len() > MAX_API {
        return Err(HeaderProblem::TooManyApi {
            max: MAX_API as u32,
        });
    }
    let mut api: Vec<String> = Vec::new();
    for name in raw.api {
        if endpoints::lookup(&name).is_none() {
            return Err(HeaderProblem::Api {
                name: shorten(&name),
            });
        }
        if !api.contains(&name) {
            api.push(name);
        }
    }

    if raw.actions.len() > MAX_ACTIONS {
        return Err(HeaderProblem::TooManyActions {
            max: MAX_ACTIONS as u32,
        });
    }
    let mut actions: Vec<PluginAction> = Vec::new();
    for a in raw.actions {
        let on: ActionTarget =
            serde_json::from_value(Value::String(a.on)).map_err(|_| HeaderProblem::Action)?;
        if !valid_id(&a.id) || actions.iter().any(|x| x.id == a.id) {
            return Err(HeaderProblem::Action);
        }
        check_text("label", &a.label, MAX_NAME, true)?;
        actions.push(PluginAction {
            id: a.id,
            on,
            label: a.label,
        });
    }

    Ok(Manifest {
        id: raw.id,
        name: raw.name,
        version: raw.version,
        description: raw.description,
        author: raw.author,
        permissions,
        api,
        actions,
    })
}

/// `^[a-z0-9][a-z0-9-]{0,63}$`。ファイル名に使うので、Windows の予約デバイス名も受け付けない。
pub fn valid_id(id: &str) -> bool {
    let plain = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    id.len() <= 64
        && id.bytes().next().is_some_and(plain)
        && id.bytes().all(|c| plain(c) || c == b'-')
        && !reserved_on_windows(id)
}

fn reserved_on_windows(id: &str) -> bool {
    matches!(id, "con" | "prn" | "aux" | "nul")
        || id
            .strip_prefix("com")
            .or_else(|| id.strip_prefix("lpt"))
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
}

fn check_text(field: &str, value: &str, max: usize, required: bool) -> Result<(), HeaderProblem> {
    let invisible = |c: char| {
        c.is_control()
            || matches!(c,
                '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}')
    };
    let ok = value.chars().count() <= max
        && !value.chars().any(invisible)
        && !(required && value.trim().is_empty());
    if ok {
        Ok(())
    } else {
        Err(HeaderProblem::Text {
            field: field.into(),
        })
    }
}

/// エラー文に載せる、スクリプト由来の文字列を短くする。
fn shorten(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source(header: serde_json::Value) -> String {
        format!("/* @tsumugi\n{header}\n*/\ntsumugi.action('add', async () => {{}});\n")
    }

    fn header() -> serde_json::Value {
        json!({
            "apiVersion": 1, "id": "clip-later", "name": "あとで読む", "version": "1.0.0",
            "api": ["clips/add-note"],
            "actions": [{ "id": "add", "on": "note", "label": "あとで読むに追加" }]
        })
    }

    fn with(key: &str, value: serde_json::Value) -> Result<Manifest, HeaderProblem> {
        let mut h = header();
        h[key] = value;
        parse(&source(h))
    }

    #[test]
    fn parses_a_valid_header() {
        let m = parse(&source(header())).unwrap();
        assert_eq!(m.id, "clip-later");
        assert_eq!(m.api, vec!["clips/add-note"]);
        assert_eq!(m.actions[0].on, ActionTarget::Note);
        assert!(m.permissions.is_empty());
        assert_eq!(m.description, "");
    }

    #[test]
    fn allows_a_bom_and_leading_blank_lines() {
        let s = format!("\u{feff}\n\n{}", source(header()));
        assert!(parse(&s).is_ok());
    }

    #[test]
    fn rejects_broken_headers() {
        assert_eq!(parse("tsumugi.action('a', f)"), Err(HeaderProblem::Missing));
        assert_eq!(parse("/* @tsumugi {"), Err(HeaderProblem::Missing));
        assert!(matches!(
            parse("/* @tsumugi { nope } */"),
            Err(HeaderProblem::Json { .. })
        ));
        let big = format!("{}{}", source(header()), " ".repeat(MAX_SOURCE_BYTES));
        assert_eq!(parse(&big), Err(HeaderProblem::TooLarge));
    }

    #[test]
    fn rejects_unknown_api_versions() {
        for v in [json!(2), json!(0), json!("1"), json!(null)] {
            assert_eq!(with("apiVersion", v), Err(HeaderProblem::ApiVersion));
        }
    }

    /// `id` はファイル名に使う。
    #[test]
    fn rejects_ids_that_are_not_safe_file_names() {
        for id in ["", "A", "-a", "a_b", "a.b", "../a", "a/b", &"a".repeat(65)] {
            assert_eq!(with("id", json!(id)), Err(HeaderProblem::Id), "{id:?}");
        }
        assert!(with("id", json!("a".repeat(64))).is_ok());
    }

    /// Windows の予約デバイス名は、`<id>.js` というファイルにできない。
    #[test]
    fn rejects_ids_that_are_reserved_on_windows() {
        for id in ["con", "prn", "aux", "nul", "com0", "com1", "lpt9"] {
            assert_eq!(with("id", json!(id)), Err(HeaderProblem::Id), "{id:?}");
        }
        for id in ["console", "com", "com10", "nul-1"] {
            assert!(with("id", json!(id)).is_ok(), "{id:?}");
        }
    }

    /// 改行や双方向制御文字で、承認ダイアログの表示を偽れないようにする。
    #[test]
    fn rejects_text_that_could_fake_the_approval_dialog() {
        for bad in [
            "a\nb",
            "a\tb",
            "a\u{202e}b",
            "a\u{2066}b",
            "a\u{2028}b",
            "a\u{200b}b",
            "a\u{61c}b",
            "a\u{2060}b",
            // 空白に見えるが、`trim` では消えない文字(名前が空欄に見える表示を作れる)。
            "\u{3164}",
            "a\u{115f}b",
            "a\u{1160}b",
            "a\u{ffa0}b",
            "a\u{180e}b",
            "a\u{34f}b",
            "a\u{ad}b",
            "a\u{fff9}b",
            "a\u{fffb}b",
            "",
            "   ",
        ] {
            assert_eq!(
                with("name", json!(bad)),
                Err(HeaderProblem::Text {
                    field: "name".into()
                }),
                "{bad:?}"
            );
        }
        assert!(matches!(
            with("version", json!("1\n2")),
            Err(HeaderProblem::Text { .. })
        ));
        assert!(matches!(
            with("author", json!("x".repeat(65))),
            Err(HeaderProblem::Text { .. })
        ));
        assert!(matches!(
            with(
                "actions",
                json!([{ "id": "add", "on": "note", "label": "a\nb" }])
            ),
            Err(HeaderProblem::Text { .. })
        ));
    }

    #[test]
    fn rejects_unknown_permissions_and_uncallable_api() {
        assert_eq!(
            with("permissions", json!(["fs:read"])),
            Err(HeaderProblem::Permission {
                name: "fs:read".into()
            })
        );
        assert_eq!(
            with("permissions", json!(["clipboard:write", "url:open"]))
                .unwrap()
                .permissions,
            vec![PluginPermission::ClipboardWrite, PluginPermission::UrlOpen]
        );
        assert_eq!(
            with("api", json!(["i/webhooks/create"])),
            Err(HeaderProblem::Api {
                name: "i/webhooks/create".into()
            })
        );
        let long: Vec<_> = (0..65).map(|_| "notes/show").collect();
        assert_eq!(
            with("api", json!(long)),
            Err(HeaderProblem::TooManyApi { max: 64 })
        );
        assert_eq!(
            with("api", json!(["notes/show", "notes/show"]))
                .unwrap()
                .api,
            vec!["notes/show"]
        );
    }

    #[test]
    fn rejects_bad_actions() {
        let one = |id: &str, on: &str| json!({ "id": id, "on": on, "label": "x" });
        assert_eq!(
            with("actions", json!([one("A", "note")])),
            Err(HeaderProblem::Action)
        );
        assert_eq!(
            with("actions", json!([one("a", "column")])),
            Err(HeaderProblem::Action)
        );
        assert_eq!(
            with("actions", json!([one("a", "note"), one("a", "user")])),
            Err(HeaderProblem::Action)
        );
        let many: Vec<_> = (0..17).map(|i| one(&format!("a{i}"), "note")).collect();
        assert_eq!(
            with("actions", json!(many)),
            Err(HeaderProblem::TooManyActions { max: 16 })
        );
    }

    /// エディターの雛形は、そのまま追加できる。
    #[test]
    fn the_editor_template_is_valid() {
        let m = parse(include_str!("../../../frontend/src/lib/pluginTemplate.txt")).unwrap();
        assert_eq!(m.id, "my-plugin");
    }

    /// ユーザーガイドのサンプルは、そのまま追加できる。
    #[test]
    fn the_user_guide_sample_is_valid() {
        let guide = include_str!("../../../docs/guide/user-guide.md");
        let from = guide.find("/* @tsumugi").unwrap();
        let len = guide[from..].find("\n```").unwrap();
        let m = parse(&guide[from..from + len]).unwrap();
        assert_eq!(m.id, "copy-link");
    }
}
