//! 追加・編集で利用者の承認が要るかの判定と、ダイアログの文(Issue #559)。

use super::endpoints::{self, Access};
use super::manifest::{Manifest, PluginPermission};
use super::settings::PluginsSettings;
use crate::domain::UiLocale;
use crate::native_text::native_text;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalKind {
    Add,
    Replace,
    /// 編集で、承認済みより増える。
    More,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub kind: ApprovalKind,
    pub name: String,
    pub version: String,
    pub read: Vec<String>,
    pub write: Vec<String>,
    pub destructive: Vec<String>,
    pub permissions: Vec<PluginPermission>,
}

pub struct DialogText {
    pub title: &'static str,
    pub body: String,
    pub ok: &'static str,
    pub cancel: &'static str,
}

/// `original` は編集前の `id`(追加は `None`)。
pub fn required(
    current: &PluginsSettings,
    original: Option<&str>,
    m: &Manifest,
) -> Option<ApprovalKind> {
    let existing = current.installed.get(&m.id);
    if original == Some(m.id.as_str()) {
        return match existing {
            Some(e)
                if m.api.iter().all(|a| e.api.contains(a))
                    && m.permissions.iter().all(|p| e.permissions.contains(p)) =>
            {
                None
            }
            Some(_) => Some(ApprovalKind::More),
            None => Some(ApprovalKind::Add),
        };
    }
    Some(if existing.is_some() {
        ApprovalKind::Replace
    } else {
        ApprovalKind::Add
    })
}

pub fn request(kind: ApprovalKind, m: &Manifest) -> ApprovalRequest {
    let mut req = ApprovalRequest {
        kind,
        name: m.name.clone(),
        version: m.version.clone(),
        read: vec![],
        write: vec![],
        destructive: vec![],
        permissions: m.permissions.clone(),
    };
    for name in &m.api {
        let list = match endpoints::lookup(name) {
            Some(e) if e.access == Access::Read => &mut req.read,
            _ if endpoints::is_destructive(name) => &mut req.destructive,
            _ => &mut req.write,
        };
        list.push(name.clone());
    }
    req
}

pub fn dialog_text(req: &ApprovalRequest, locale: UiLocale) -> DialogText {
    let t = native_text(locale);
    let or_none = |items: &[String]| {
        if items.is_empty() {
            t.plugin_none.to_string()
        } else {
            items.join(", ")
        }
    };
    let permissions: Vec<String> = req
        .permissions
        .iter()
        .map(|p| {
            match p {
                PluginPermission::ClipboardWrite => t.plugin_perm_clipboard,
                PluginPermission::UrlOpen => t.plugin_perm_url,
            }
            .to_string()
        })
        .collect();
    let mut body = format!("{}\n{}: {}\n", req.name, t.plugin_version, req.version);
    if req.kind == ApprovalKind::Replace {
        body.push_str(&format!("{}\n", t.plugin_replace_note));
    }
    body.push_str(&format!("\n{}\n", t.plugin_warning));
    if !req.destructive.is_empty() {
        body.push_str(&format!(
            "\n{}:\n{}\n",
            t.plugin_destructive,
            req.destructive.join(", ")
        ));
    }
    body.push_str(&format!(
        "\n{}: {}\n{}: {}\n{}: {}",
        t.plugin_write,
        or_none(&req.write),
        t.plugin_read,
        or_none(&req.read),
        t.plugin_permissions,
        or_none(&permissions),
    ));
    DialogText {
        title: match req.kind {
            ApprovalKind::Add => t.plugin_add_title,
            ApprovalKind::Replace => t.plugin_replace_title,
            ApprovalKind::More => t.plugin_more_title,
        },
        body,
        ok: t.plugin_add_ok,
        cancel: t.plugin_cancel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::settings::InstalledPlugin;

    fn manifest(id: &str, api: &[&str], permissions: &[PluginPermission]) -> Manifest {
        Manifest {
            id: id.into(),
            name: "Name".into(),
            version: "1.0".into(),
            description: String::new(),
            author: String::new(),
            permissions: permissions.to_vec(),
            api: api.iter().map(|s| s.to_string()).collect(),
            actions: vec![],
        }
    }

    fn installed() -> PluginsSettings {
        let mut p = PluginsSettings::default();
        p.installed.insert(
            "a".into(),
            InstalledPlugin {
                enabled: true,
                permissions: vec![PluginPermission::UrlOpen],
                api: vec!["notes/show".into(), "clips/add-note".into()],
            },
        );
        p
    }

    /// spec の「承認ダイアログ」の表。
    #[test]
    fn asks_as_the_spec_table_says() {
        use ApprovalKind::*;
        let now = installed();
        let same = manifest("a", &["notes/show"], &[]);
        assert_eq!(required(&now, None, &manifest("b", &[], &[])), Some(Add));
        assert_eq!(required(&now, None, &same), Some(Replace));
        assert_eq!(required(&now, Some("a"), &same), None);
        assert_eq!(
            required(&now, Some("a"), &manifest("a", &["notes/delete"], &[])),
            Some(More)
        );
        assert_eq!(
            required(
                &now,
                Some("a"),
                &manifest("a", &[], &[PluginPermission::ClipboardWrite])
            ),
            Some(More)
        );
        assert_eq!(
            required(&now, Some("a"), &manifest("b", &[], &[])),
            Some(Add)
        );
        assert_eq!(required(&now, Some("b"), &same), Some(Replace));
        assert_eq!(
            required(&now, Some("c"), &manifest("c", &[], &[])),
            Some(Add)
        );
    }

    /// 注意が必要な書き込みを 1 行ずつ並べると、数十件でダイアログが画面より高くなって、
    /// 「追加する」が押せなくなる。続けて書けば、ダイアログの幅で折り返される。
    #[test]
    fn many_destructive_writes_do_not_make_the_dialog_tall() {
        let names: Vec<String> = ["following/create", "blocking/create", "mute/create"]
            .iter()
            .chain(["notes/delete", "drive/files/delete", "i/update"].iter())
            .map(|s| s.to_string())
            .collect();
        let req = ApprovalRequest {
            kind: ApprovalKind::Add,
            name: "N".into(),
            version: "1".into(),
            destructive: names,
            write: vec![],
            read: vec![],
            permissions: vec![],
        };
        let body = dialog_text(&req, UiLocale::Ja).body;
        let section = body
            .split("\n\n")
            .find(|s| s.contains("notes/delete"))
            .unwrap();
        assert!(section.lines().count() <= 2, "{section}");
    }

    #[test]
    fn dialog_lists_everything_and_separates_destructive_writes() {
        let m = manifest(
            "a",
            &["notes/show", "notes/create", "notes/delete"],
            &[PluginPermission::ClipboardWrite],
        );
        let req = request(ApprovalKind::Add, &m);
        assert_eq!(req.read, vec!["notes/show"]);
        assert_eq!(req.write, vec!["notes/create"]);
        assert_eq!(req.destructive, vec!["notes/delete"]);
        let text = dialog_text(&req, UiLocale::Ja);
        for part in ["Name", "1.0", "notes/show", "notes/create", "notes/delete"] {
            assert!(text.body.contains(part), "{part}: {}", text.body);
        }
        // 長い一覧で画面からはみ出ても見えるように、注意書きと危険なものを先に出す。
        let at = |s: &str| text.body.find(s).unwrap();
        assert!(at("notes/delete") < at("notes/create"));
        assert!(at("信頼できるもの") < at("notes/delete"));
    }
}
