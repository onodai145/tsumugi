/* @tsumugi
{ "apiVersion": 1,
  "id": "user-stats", "name": "ユーザーの数字", "version": "1.0.0",
  "description": "ユーザーのノート数、フォロー数、フォロワー数を表示します。",
  "api": ["users/show"],
  "actions": [{ "id": "show", "on": "user", "label": "ノート数とフォロー数" }] }
*/

// Misskey の API は、ヘッダーの "api" に書いたものだけを tsumugi.api で呼べます。
tsumugi.action("show", async ({ user }) => {
  const detail = await tsumugi.api("users/show", { userId: user.id });
  // 見せない設定の人数は、0 で返ります。公開でない設定で 0 のときは「非公開」と表示します。
  const count = (value, visibility) =>
    value === 0 && visibility !== "public" ? "非公開" : (value ?? "不明");
  return {
    message:
      `@${user.username}: ノート ${detail.notesCount ?? "不明"}` +
      ` / フォロー中 ${count(detail.followingCount, detail.followingVisibility)}` +
      ` / フォロワー ${count(detail.followersCount, detail.followersVisibility)}`,
  };
});
