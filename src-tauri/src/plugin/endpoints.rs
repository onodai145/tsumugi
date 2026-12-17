//! プラグインが呼べる Misskey のエンドポイント(Issue #559)。表は
//! `scripts/gen-plugin-endpoints.py` が API の定義から作る。

use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub name: &'static str,
    pub access: Access,
}

static TABLE: LazyLock<BTreeMap<String, Access>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("endpoints.json")).expect("endpoints.json is valid")
});

#[cfg(test)]
fn table() -> impl Iterator<Item = (&'static str, &'static Access)> {
    TABLE.iter().map(|(k, v)| (k.as_str(), v))
}

/// 名前の完全一致で引く。正規化はしない。URL は、返した `name`(表の項目)から組み立てる。
pub fn lookup(name: &str) -> Option<Endpoint> {
    if name.starts_with('/') || name.contains("..") || name.contains(['?', '#', '%']) {
        return None;
    }
    TABLE.get_key_value(name).map(|(k, access)| Endpoint {
        name: k.as_str(),
        access: *access,
    })
}

/// 承認の画面で目立たせる書き込み(削除、フォロー、ブロック、ミュート、プロフィールの変更、通報)。
pub fn is_destructive(name: &str) -> bool {
    const PREFIXES: [&str; 5] = [
        "following/",
        "blocking/",
        "mute/",
        "renote-mute/",
        "notes/thread-muting/",
    ];
    const NAMES: [&str; 3] = ["i/update", "users/report-abuse", "notes/unrenote"];
    lookup(name).is_some_and(|e| e.access == Access::Write)
        && (NAMES.contains(&name)
            || PREFIXES.iter().any(|p| name.starts_with(p))
            || matches!(
                name.rsplit('/').next(),
                Some("delete" | "remove" | "remove-note" | "pull")
            ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::miauth::PERMISSIONS;
    use serde_json::Value;

    fn definition() -> Value {
        serde_json::from_str(include_str!("../../openapi/misskey-api-doc.json")).unwrap()
    }

    fn description(def: &Value, name: &str) -> String {
        def["paths"][format!("/{name}")]["post"]["description"]
            .as_str()
            .unwrap_or_else(|| panic!("定義に無い: {name}"))
            .to_string()
    }

    fn permission(desc: &str) -> Option<&str> {
        let rest = desc.split_once("**Permission**: *")?.1;
        rest.split_once('*').map(|(p, _)| p)
    }

    #[test]
    fn every_entry_is_allowed_by_the_definition() {
        let def = definition();
        for (name, access) in table() {
            let desc = description(&def, name);
            match permission(&desc) {
                Some(p) => {
                    assert!(PERMISSIONS.contains(&p), "持っていない権限: {name} {p}");
                    assert_eq!(*access == Access::Write, p.starts_with("write:"), "{name}");
                }
                None => {
                    assert!(desc.contains("**Credential required**: *No*"), "{name}");
                    assert_eq!(*access, Access::Read, "{name}");
                }
            }
        }
    }

    /// 持っている権限の API は、禁止リストに無ければすべて表にある(表の作り直し忘れを見つける)。
    #[test]
    fn every_permitted_endpoint_is_listed_unless_blocked() {
        let def = definition();
        for path in def["paths"].as_object().unwrap().keys() {
            let name = path.trim_start_matches('/');
            let desc = description(&def, name);
            if permission(&desc).is_some_and(|p| PERMISSIONS.contains(&p)) && !is_blocked(name) {
                assert!(lookup(name).is_some(), "表に無い: {name}");
            }
        }
    }

    /// 禁止リスト。spec の表と同じもの。
    fn is_blocked(name: &str) -> bool {
        ["i/webhooks/", "i/registry/", "auth/", "app/", "miauth/"]
            .iter()
            .any(|p| name.starts_with(p))
            || [
                "notes/drafts/create",
                "notes/drafts/update",
                "ap/show",
                "federation/update-remote-user",
                "fetch-rss",
                "drive/files/upload-from-url",
                "drive/files/create",
                "i/revoke-token",
                "my/apps",
                "signup",
                "signup-pending",
                "request-reset-password",
                "reset-password",
                "reset-db",
                "test",
            ]
            .contains(&name)
    }

    #[test]
    fn blocked_endpoints_are_not_listed() {
        for (name, _) in table() {
            assert!(!is_blocked(name), "{name}");
        }
        for name in [
            "i/webhooks/create",
            "i/registry/set",
            "notes/drafts/create",
            "ap/show",
            "drive/files/upload-from-url",
            "miauth/gen-token",
            "my/apps",
            "i/change-password",
            "i/delete-account",
            "i/regenerate-token",
            "i/2fa/register",
            "admin/meta",
        ] {
            assert!(lookup(name).is_none(), "{name}");
        }
    }

    #[test]
    fn lookup_is_exact() {
        assert_eq!(lookup("notes/create").unwrap().access, Access::Write);
        assert_eq!(lookup("notes/show").unwrap().access, Access::Read);
        for name in [
            "/notes/show",
            "notes/show/",
            "notes//show",
            "Notes/show",
            "notes/show?x",
            "notes/show#x",
            "notes%2Fshow",
            "clips/../notes/show",
            " notes/show",
            "",
        ] {
            assert!(lookup(name).is_none(), "{name:?}");
        }
    }

    #[test]
    fn destructive_endpoints_are_marked() {
        for name in [
            "notes/delete",
            "notes/unrenote",
            "clips/remove-note",
            "users/lists/pull",
            "following/create",
            "blocking/create",
            "mute/create",
            "renote-mute/create",
            "notes/thread-muting/create",
            "i/update",
            "users/report-abuse",
        ] {
            assert!(is_destructive(name), "{name}");
        }
        for name in [
            "notes/create",
            "clips/add-note",
            "following/list",
            "notes/show",
        ] {
            assert!(!is_destructive(name), "{name}");
        }
    }
}
