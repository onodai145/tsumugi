/* @tsumugi
{ "apiVersion": 1,
  "id": "quick-reaction", "name": "ワンタップでリアクション", "version": "1.0.0",
  "description": "決まったリアクションを、ノートのメニューから付けます。",
  "api": ["notes/reactions/create"],
  "actions": [{ "id": "react", "on": "note", "label": "👍 を付ける" }] }
*/

// 付けるリアクション。カスタム絵文字は ":blobcat:" のように書きます。
// 変えるときは、ヘッダーの "label" も合わせて変えてください。
const REACTION = "👍";

// 書き込みの API を呼ぶ例です。
// 注意: 別のリアクションを付けたノートで実行すると、このリアクションに置き換わります。
tsumugi.action("react", async ({ note }) => {
  try {
    await tsumugi.api("notes/reactions/create", { noteId: note.id, reaction: REACTION });
  } catch (e) {
    // 通知は 500 文字までなので、長いエラー文は切り詰めます。
    const reason = Array.from(String(e.message)).slice(0, 200).join("");
    return { message: `リアクションできませんでした: ${reason}` };
  }
  return { message: `${REACTION} を付けました` };
});
