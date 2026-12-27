/* @tsumugi
{ "apiVersion": 1,
  "id": "read-later", "name": "あとで読む", "version": "1.0.0",
  "description": "ノートを 50 件まで覚えておき、一覧を Markdown でコピーします。",
  "permissions": ["clipboard:write"],
  "actions": [
    { "id": "save", "on": "note", "label": "あとで読むに保存" },
    { "id": "list", "on": "note", "label": "あとで読むの一覧をコピー" }
  ] }
*/

// 保存領域(tsumugi.storage)を使う例です。上限は 64 KiB なので、件数と 1 件の長さを抑えます。
// 保存した内容は、この端末のプラグインの保存領域に残ります。
const MAX_ITEMS = 50;
const SUMMARY_CHARS = 40;

tsumugi.action("save", async ({ note }) => {
  const host = note.user.host ? `@${note.user.host}` : "";
  // CW があれば、本文の代わりに CW を覚えます。
  const summary = Array.from((note.cw ?? note.text ?? "").replace(/\s+/g, " ").trim())
    .slice(0, SUMMARY_CHARS)
    .join("");
  const items = (await tsumugi.storage.get("items")) ?? [];
  const next = [
    { url: note.url, by: `@${note.user.username}${host}`, summary },
    ...items.filter((item) => item.url !== note.url),
  ].slice(0, MAX_ITEMS);
  await tsumugi.storage.set("items", next);
  return { message: `保存しました(${next.length} 件)` };
});

tsumugi.action("list", async () => {
  const items = (await tsumugi.storage.get("items")) ?? [];
  if (items.length === 0) return { message: "保存したノートはありません" };
  const lines = items.map((item) => `- [${item.by}](${item.url}) ${item.summary}`.trimEnd());
  return { clipboard: lines.join("\n"), message: `${items.length} 件をコピーしました` };
});
