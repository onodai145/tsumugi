//! スクリプトに渡すノートとユーザー(Issue #559)。Misskey の API の応答の一部で、
//! ここに挙げた項目だけを詰め替える。tsumugi が足すのは `url` だけ。

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUser {
    id: String,
    username: String,
    host: Option<String>,
    name: Option<String>,
    #[serde(skip_deserializing)]
    url: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginFile {
    url: Option<String>,
    name: String,
    #[serde(rename = "type")]
    mime: String,
    #[serde(default)]
    is_sensitive: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginNote {
    id: String,
    created_at: String,
    text: Option<String>,
    cw: Option<String>,
    visibility: String,
    #[serde(default)]
    local_only: bool,
    reply_id: Option<String>,
    renote_id: Option<String>,
    renote: Option<Box<PluginNote>>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    files: Vec<PluginFile>,
    user: PluginUser,
    #[serde(skip_deserializing)]
    url: String,
}

fn fill_user(user: &mut PluginUser, host: &str) {
    let remote = user
        .host
        .as_ref()
        .map(|h| format!("@{h}"))
        .unwrap_or_default();
    user.url = format!("https://{host}/@{}{remote}", user.username);
}

fn fill_note(note: &mut PluginNote, host: &str) {
    note.url = format!("https://{host}/notes/{}", note.id);
    fill_user(&mut note.user, host);
}

pub fn note_input(raw: Value, host: &str) -> serde_json::Result<Value> {
    let mut raw = raw;
    // 引用・リノート先は 1 階層だけ。
    if let Some(renote) = raw.get_mut("renote").and_then(Value::as_object_mut) {
        renote.remove("renote");
    }
    let mut note: PluginNote = serde_json::from_value(raw)?;
    fill_note(&mut note, host);
    if let Some(renote) = note.renote.as_mut() {
        fill_note(renote, host);
    }
    serde_json::to_value(note)
}

pub fn user_input(raw: Value, host: &str) -> serde_json::Result<Value> {
    let mut user: PluginUser = serde_json::from_value(raw)?;
    fill_user(&mut user, host);
    serde_json::to_value(user)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw_note() -> Value {
        json!({
            "id": "n1", "createdAt": "2026-12-14T00:00:00.000Z", "text": "hi", "cw": null,
            "visibility": "followers", "localOnly": true, "replyId": null, "renoteId": "n0",
            "renote": {
                "id": "n0", "createdAt": "2026-12-13T00:00:00.000Z", "text": "base",
                "visibility": "public",
                "user": { "id": "u2", "username": "b", "host": "remote.example", "name": "B" },
                "renote": { "id": "deeper" }
            },
            "tags": ["t"],
            "files": [{ "url": "https://f/1.png", "name": "1.png", "type": "image/png",
                        "isSensitive": true, "md5": "x" }],
            "user": { "id": "u1", "username": "a", "host": null, "name": null, "email": "x@y" },
            "myReaction": "👍", "reactions": { "👍": 1 }
        })
    }

    #[test]
    fn note_keeps_only_the_listed_fields() {
        let v = note_input(raw_note(), "home.example").unwrap();
        assert_eq!(v["url"], "https://home.example/notes/n1");
        assert_eq!(v["createdAt"], "2026-12-14T00:00:00.000Z");
        assert_eq!(v["visibility"], "followers");
        assert_eq!(v["localOnly"], true);
        assert_eq!(v["files"][0]["type"], "image/png");
        assert_eq!(v["files"][0]["isSensitive"], true);
        assert_eq!(v["user"]["url"], "https://home.example/@a");
        assert_eq!(v["renote"]["url"], "https://home.example/notes/n0");
        assert_eq!(
            v["renote"]["user"]["url"],
            "https://home.example/@b@remote.example"
        );
        assert!(v["renote"].get("renote").is_none_or(Value::is_null));
        for gone in ["myReaction", "reactions"] {
            assert!(v.get(gone).is_none(), "{gone}");
        }
        assert!(v["user"].get("email").is_none());
        assert!(v["files"][0].get("md5").is_none());
    }

    #[test]
    fn user_keeps_only_the_listed_fields() {
        let v = user_input(
            json!({ "id": "u1", "username": "a", "host": null, "name": "A", "email": "x@y" }),
            "home.example",
        )
        .unwrap();
        assert_eq!(
            v,
            json!({ "id": "u1", "username": "a", "host": null, "name": "A",
                    "url": "https://home.example/@a" })
        );
    }
}
