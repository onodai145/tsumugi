/* @tsumugi
{ "apiVersion": 1,
  "id": "copy-markdown", "name": "Markdown でコピー", "version": "1.0.0",
  "description": "ノートの投稿者、本文の引用、リンクを Markdown にしてコピーします。",
  "permissions": ["clipboard:write"],
  "actions": [{ "id": "copy", "on": "note", "label": "Markdown でコピー" }] }
*/

// ノートの操作は、受け取った { note } から文字列を組み立てて返すだけで作れます。
tsumugi.action("copy", async ({ note }) => {
  const host = note.user.host ? `@${note.user.host}` : "";
  const lines = [`[@${note.user.username}${host} のノート](${note.url})`];
  if (note.cw !== null) lines.push("", `CW: ${note.cw}`);
  if (note.text) lines.push("", ...note.text.split("\n").map((line) => `> ${line}`));
  return { clipboard: lines.join("\n"), message: "コピーしました" };
});
