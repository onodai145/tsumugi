/* @tsumugi
{ "apiVersion": 1,
  "id": "web-search", "name": "本文で Web 検索", "version": "1.0.0",
  "description": "公開ノートの本文の先頭を、ブラウザで検索します。",
  "permissions": ["url:open"],
  "actions": [{ "id": "search", "on": "note", "label": "本文で Web 検索" }] }
*/

const SEARCH_URL = "https://duckduckgo.com/?q=";
const MAX_CHARS = 100;

// URL を開くと、URL に入れた内容が相手のサーバーに送られます。
// ホーム、フォロワー限定、ダイレクト、連合なしのノートは送りません。
tsumugi.action("search", async ({ note }) => {
  if (note.visibility !== "public" || note.localOnly) {
    return { message: "公開ではないノートは検索に送りません" };
  }
  const text = (note.text ?? "").replace(/\s+/g, " ").trim();
  if (!text) return { message: "検索する本文がありません" };
  // Array.from で区切ると、絵文字が途中で切れません。
  const query = Array.from(text).slice(0, MAX_CHARS).join("");
  return { openUrl: SEARCH_URL + encodeURIComponent(query) };
});
