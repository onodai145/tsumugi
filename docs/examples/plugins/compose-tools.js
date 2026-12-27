/* @tsumugi
{ "apiVersion": 1,
  "id": "compose-tools", "name": "投稿欄の道具", "version": "1.0.0",
  "description": "投稿欄の本文に、引用記号を付ける、1 行目を CW にする、全角英数字を半角にする操作を追加します。",
  "actions": [
    { "id": "quote", "on": "compose", "label": "引用記号を付ける" },
    { "id": "cw", "on": "compose", "label": "1 行目を CW にする" },
    { "id": "halfwidth", "on": "compose", "label": "英数字を半角にする" }
  ] }
*/

// 投稿欄の操作は、{ compose: { text, cw } } を返すと本文と CW を置き換えます。
// 返さない項目は変わりません。
tsumugi.action("quote", async ({ compose }) => {
  if (!compose.text) return { message: "本文がありません" };
  return { compose: { text: compose.text.split("\n").map((line) => `> ${line}`).join("\n") } };
});

tsumugi.action("cw", async ({ compose }) => {
  if (compose.cw) return { message: "CW がすでに入っています" };
  const [first, ...rest] = compose.text.split("\n");
  if (rest.length === 0) return { message: "2 行以上の本文が必要です" };
  // cw を空文字にすると「CW を外す」になり、1 行目が消えるだけになります。
  if (!first.trim()) return { message: "1 行目が空です" };
  return { compose: { cw: first, text: rest.join("\n") } };
});

tsumugi.action("halfwidth", async ({ compose }) => {
  const text = compose.text.replace(/[Ａ-Ｚａ-ｚ０-９]/g, (c) =>
    String.fromCharCode(c.charCodeAt(0) - 0xfee0),
  );
  if (text === compose.text) return { message: "全角の英数字はありません" };
  return { compose: { text } };
});
