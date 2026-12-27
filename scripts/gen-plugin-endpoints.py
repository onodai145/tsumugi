#!/usr/bin/env python3
"""プラグインが呼べる Misskey のエンドポイントの表を作る(Issue #559)。

使い方: python3 scripts/gen-plugin-endpoints.py
API 定義(src-tauri/openapi/)か、tsumugi が要求する権限(session/miauth.rs)を変えたら実行する。
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFINITION = ROOT / "src-tauri/openapi/misskey-api-doc.json"
MIAUTH = ROOT / "src-tauri/src/session/miauth.rs"
OUT = ROOT / "src-tauri/src/plugin/endpoints.json"

# 認証が要らないもののうち、呼べるもの(完全な一覧)。
NO_CREDENTIAL = """
notes notes/show notes/show-partial-bulk notes/children notes/conversation notes/replies
notes/renotes notes/reactions notes/clips notes/search notes/search-by-tag notes/featured
notes/local-timeline notes/global-timeline
users users/show users/search users/search-by-username-and-host users/notes users/followers
users/following users/reactions users/clips users/pages users/flashs users/gallery/posts
users/featured-notes users/achievements users/get-frequently-replied-users pinned-users
channels/show channels/search channels/featured channels/timeline
hashtags/list hashtags/search hashtags/show hashtags/trend hashtags/users
meta server-info stats emoji emojis announcements announcements/show get-avatar-decorations
get-online-users-count roles/show roles/users pages/show pages/featured flash/show flash/search
flash/featured gallery/posts gallery/posts/show gallery/featured gallery/popular
federation/instances federation/show-instance federation/stats federation/followers
federation/following federation/users
""".split()

# 権限があっても呼べないもの。理由は spec の表を参照。
# API の定義(openapi のスナップショット)を更新したときは、新しく許可される API に、サーバーが
# 引数で決まる相手へ自分で問い合わせるもの(リモートユーザーの解決、URL の取得など)が無いか、
# 本家の実装で確かめ直す。引数だけを断るものは `src-tauri/src/plugin/host.rs` の
# `refuse_server_side_fetch` にある(spec の「残るリスク」)。
BLOCKED_PREFIXES = ("i/webhooks/", "i/registry/", "auth/", "app/", "miauth/")
BLOCKED = {
    "notes/drafts/create", "notes/drafts/update",
    "ap/show", "federation/update-remote-user", "fetch-rss", "drive/files/upload-from-url",
    "drive/files/create",
    "i/revoke-token", "my/apps",  # my/apps は OAuth アプリの secret を返しうる
    "signup", "signup-pending", "request-reset-password", "reset-password",
    "reset-db", "test",
}


def permissions():
    source = MIAUTH.read_text(encoding="utf-8")
    block = source[source.index("pub const PERMISSIONS"):]
    block = block[: block.index("];")]
    return set(re.findall(r'"((?:read|write):[a-z-]+)"', block))


def build():
    paths = json.loads(DEFINITION.read_text(encoding="utf-8"))["paths"]
    held = permissions()
    table = {}
    for path, item in paths.items():
        name = path.removeprefix("/")
        if name in BLOCKED or name.startswith(BLOCKED_PREFIXES):
            continue
        description = item.get("post", {}).get("description", "")
        permission = re.search(r"\*\*Permission\*\*: \*([^*]+)\*", description)
        credential = re.search(r"\*\*Credential required\*\*: \*(\w+)\*", description)
        if permission:
            if permission.group(1) in held:
                table[name] = "write" if permission.group(1).startswith("write:") else "read"
        elif credential and credential.group(1) == "No" and name in NO_CREDENTIAL:
            table[name] = "read"
    missing = [name for name in NO_CREDENTIAL if name not in table]
    if missing:
        sys.exit(f"許可リストの名前が、定義に無いか認証が要る: {missing}")
    return table


if __name__ == "__main__":
    OUT.write_text(json.dumps(build(), indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(f"wrote {OUT.relative_to(ROOT)}")
