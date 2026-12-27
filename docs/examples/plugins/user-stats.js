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
  const count = (value) => value ?? "非公開";
  return {
    message:
      `@${user.username}: ノート ${count(detail.notesCount)}` +
      ` / フォロー中 ${count(detail.followingCount)}` +
      ` / フォロワー ${count(detail.followersCount)}`,
  };
});
