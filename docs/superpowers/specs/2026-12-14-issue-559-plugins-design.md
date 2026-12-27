# プラグイン機能(実験的)の設計 (Issue #559)

## 目的

利用者が書いた小さなスクリプトで、tsumugi の操作を増やせるようにする。まず自分用で、いずれ共有もしたい。そのため、権限と隔離は最初から入れ、配布の仕組みと API の固定は後回しにする。

本家 Misskey の AiScript プラグインとは互換を持たせない。

## 範囲

### この段階で作るもの

- Misskey の API への中継(`tsumugi.api`)
- 利用者が押したときに動く操作の追加: ノートのメニュー、ユーザーのメニュー、投稿欄
- プラグインの追加(ファイルを選ぶ、またはエディターに書く・貼り付ける)、編集、有効・無効、削除、権限の承認
- 実験的機能の全体スイッチ(初期値はオフ)
- デスクトップ(Linux / Windows / macOS)と Android

### 作らないもの

- キーボードショートカットへの割り当て(次の段階。キー設定の保存形式の変更が要る)
- 自動化(ノートや通知の到着で動く処理)、表示の書き換え、独自カラム
- 任意の外部通信(Webhook など)
- 実行中の対話(確認や入力のダイアログ)
- 配布の仕組み、API の互換の保証(Misskey の API が変わると、プラグインは壊れる)

## 実行エンジン

QuickJS を使う(`rquickjs = "=0.15.0"`、feature は `futures`、Android だけ `bindgen` を足す)。`spike/plugin-engine` ブランチの検証で、次を確かめた。

- Linux、Windows(MSVC)、macOS(arm64)、Android の arm64(Pixel 8 Pro の実機)と x86_64 / x86(エミュレーター)で、無限ループの中断、メモリ上限、深い再帰の停止、非同期のホスト呼び出しが効く
- macOS の x86_64 と Android の armv7 は、ビルドだけを確かめた
- 初期状態のスクリプトからは、ファイル、通信、プロセスの手段が見えない。`import()` もローダーが無いので失敗する

制約:

- `parallel` feature(上流では実験的)を使わないので、future は `Send` でない。専用のスレッドで動かす
- `rust-alloc` / `allocator` feature が有効だと、メモリ上限が黙って効かなくなる。アプリ側の単体テストで、上限を超える確保が失敗することを確かめる

## プラグインの形

1 つの `.js` ファイル(UTF-8、256 KiB まで)。先頭の `/* @tsumugi ... */` コメントに、JSON のヘッダーを書く。

```js
/* @tsumugi
{ "apiVersion": 1,
  "id": "clip-later", "name": "あとで読む", "version": "1.0.0",
  "api": ["clips/add-note"],
  "actions": [{ "id": "add", "on": "note", "label": "あとで読むに追加" }] }
*/
tsumugi.action("add", async ({ note }) => {
  await tsumugi.api("clips/add-note", { clipId: "...", noteId: note.id });
  return { message: "追加しました" };
});
```

| 項目 | 内容 |
|---|---|
| `apiVersion` | 必須。今は `1` だけ。知らない値は追加を拒否する |
| `id` | `^[a-z0-9][a-z0-9-]{0,63}$`。ファイル名に使うので、この形以外は拒否する |
| `name` / `version` / `description` / `author` | 文字列。`id`、`name`、`version` は必須 |
| `permissions` | 端末側の権限。`clipboard:write`、`url:open`。知らない名前があれば追加を拒否する |
| `api` | 呼ぶ Misskey のエンドポイント名。64 個まで。呼べないものがあれば追加を拒否する |
| `actions` | 16 個まで。`on` は `note` / `user` / `compose` |

メニューはヘッダーだけから組み立てる。追加や一覧の表示では、コードを実行しない。

## スクリプトから使える API

`apiVersion` 1 の範囲は次の 3 つ。tsumugi 独自の機能(読み上げ、通知音など)は、後で `tsumugi.tts` のような別の名前で足す。`tsumugi.api` は Misskey 専用にする。

### 操作の登録と戻り値

`tsumugi.action(id, handler)` で登録する。`handler` は `{ note }`、`{ user }`、`{ compose: { text, cw } }` のどれかを受け取る。戻り値(すべて省略可)は次のとおり。

| 戻り値 | 動き | 権限 | 上限 |
|---|---|---|---|
| `message` | 画面の通知に出す | 不要 | 500 文字 |
| `clipboard` | Rust 側でクリップボードに書く(`tauri-plugin-clipboard-manager`。Android も対応) | `clipboard:write` | 64 KiB |
| `openUrl` | URL を見せて確認してから、OS のブラウザで開く。`http` / `https` だけ | `url:open` | 2048 文字 |
| `compose` | 投稿欄の本文と CW を置き換える(`compose` の操作だけ) | 不要 | 64 KiB |

権限の無い戻り値が 1 つでもあれば、何も適用せずにエラーにする。

### `tsumugi.api(endpoint, params)`

Misskey の API への中継。tsumugi は同じ API を作り直さず、確認してからトークンを付けて送り(`MisskeyClient::post`)、応答の JSON をそのまま返す。

- ヘッダーの `api` に無いエンドポイントは呼べない
- エンドポイント名は、生成した表との**完全一致**で引く(正規化しない)。`..`、`?`、`#`、`%`、先頭の `/` を含む名前は拒否する。URL は、スクリプトの文字列ではなく、表の項目から組み立てる
- アカウントは、操作を押したカラム(投稿欄では選択中の投稿アカウント)に固定する。スクリプトは選べない
- トークンはスクリプトに渡さない。`params` の `i` は捨てる
- パラメータと応答は解釈しない。例外は `notes/create` で、`visibility` を必須にする(既定値で意図せず公開しない)
- 応答は 1 MiB まで

### `tsumugi.storage.get(key)` / `set(key, value)`

権限は不要。プラグインごとに 64 KiB まで。

### 呼べるエンドポイント

対応表は、リポジトリの API 定義(`src-tauri/openapi/misskey-api-doc.json`)から `scripts/gen-plugin-endpoints.py` で生成し、`src-tauri/src/plugin/endpoints.json` に置く。

| 定義上の扱い | 扱い |
|---|---|
| tsumugi のトークンが持つ権限が要る | 呼べる。権限が `write:` で始まれば書き込み |
| 認証が要らない | 下の許可リストにあるものだけ呼べる(参照扱い)。トークン付きで送るので、自分に見えるフォロワー限定の内容も返る |
| tsumugi に無い権限が要る、認証は要るが権限の指定が無い | 呼べない(サーバー側でも拒否される) |
| 定義に無い(フォークの独自 API など) | 呼べない |

認証が要らないもののうち、呼べるのは次のとおり(完全な一覧。前方一致やワイルドカードは使わない)。

- **ノート:** `notes`、`notes/show`、`notes/show-partial-bulk`、`notes/children`、`notes/conversation`、`notes/replies`、`notes/renotes`、`notes/reactions`、`notes/clips`、`notes/search`、`notes/search-by-tag`、`notes/featured`、`notes/local-timeline`、`notes/global-timeline`
- **ユーザー:** `users`、`users/show`、`users/search`、`users/search-by-username-and-host`、`users/notes`、`users/followers`、`users/following`、`users/reactions`、`users/clips`、`users/pages`、`users/flashs`、`users/gallery/posts`、`users/featured-notes`、`users/achievements`、`users/get-frequently-replied-users`、`pinned-users`
- **チャンネル、ハッシュタグ:** `channels/show`、`channels/search`、`channels/featured`、`channels/timeline`、`hashtags/list`、`hashtags/search`、`hashtags/show`、`hashtags/trend`、`hashtags/users`
- **その他:** `meta`、`server-info`、`stats`、`emoji`、`emojis`、`announcements`、`announcements/show`、`get-avatar-decorations`、`get-online-users-count`、`roles/show`、`roles/users`、`pages/show`、`pages/featured`、`flash/show`、`flash/search`、`flash/featured`、`gallery/posts`、`gallery/posts/show`、`gallery/featured`、`gallery/popular`、`federation/instances`、`federation/show-instance`、`federation/stats`、`federation/followers`、`federation/following`、`federation/users`

次は、権限があっても呼べないものにする(禁止リスト)。

| エンドポイント | 理由 |
|---|---|
| `i/webhooks/*` | プラグインを消した後も、サーバーが外へ通知を送り続ける |
| `i/registry/*` | 他のクライアント(本家の Web 版の設定など)と共有する保存領域で、読み書きできると他のクライアントに影響する。プラグインには `tsumugi.storage` がある |
| `notes/drafts/create`、`notes/drafts/update` | `write:account` だけで予約投稿ができ、投稿の権限と `visibility` の確認を回り込める |
| `ap/show`、`federation/update-remote-user`、`fetch-rss`、`drive/files/upload-from-url` | サーバーに外部への取得をさせられる |
| `auth/*`、`app/*`、`miauth/*`、`i/revoke-token`、`my/apps`(OAuth アプリの secret を返しうる)、登録、パスワードの再設定、`reset-db`、`test` | プラグインが触る理由が無い |
| `drive/files/create` | 送る形式が違うので、今回は対象外 |

追加の画面には、`api` の一覧を「参照」「書き込み」に分けて出す。削除、フォロー、ブロック、ミュート、プロフィールの変更は目立たせる。

### ノートとユーザーの形

入力の `note` / `user` は、**Misskey の API の応答の一部**にする(フィールド名と値を `api()` の応答にそろえる)。`domain::Note` / `User` を直接渡さず、専用の型に詰め替える(`mcp/dto.rs` と同じ考え方)。内部の型を変えても、プラグインが壊れないようにする。

- ノート: `id`、`createdAt`(ISO 8601)、`text`、`cw`、`visibility`、`localOnly`、`replyId`、`renoteId`、`renote`(1 階層)、`tags`、`files`(`url`、`name`、`type`、`isSensitive`)、`user`
- ユーザー: `id`、`username`、`host`、`name`
- tsumugi が足す項目は、ノートとユーザーの `url` だけ

## 実行と制限

- 専用のスレッド(current_thread の tokio ランタイム)を 1 本立て、`tts` と同じく `run_supervised` で監視する。スイッチがオンになり、最初の操作が来るまで立てない
- 呼び出しのたびに、QuickJS のランタイムを作り直す。状態は次の呼び出しに残らない(残すものは `storage`)
- 呼び出しは 1 件ずつ順に実行する。待ちは 4 件までで、超えたら断る
- 上限

| 対象 | 値 |
|---|---|
| メモリ | 32 MiB |
| スタック | 256 KiB |
| スクリプトの実行時間(ホスト呼び出しの待ちは含めない) | 5 秒 |
| 1 回の呼び出し全体 | 60 秒 |
| `tsumugi.api` の呼び出し | 10 回(うち書き込みは 3 回) |

- 全体スイッチのオフと、プラグインの無効化・削除では、実行中の呼び出しも中断する

## 保存

- コード: `app_data_dir/plugins/<id>.js`
- 保存領域: `app_data_dir/plugins/<id>.storage.json`
- 状態: `SettingsData.plugins`(全体の有効、各プラグインの有効と承認した権限)。`SettingsStore` の更新は `update` を通し、`update_ops` のテストに足す
- 設定のエクスポートには含めず、インポートでは現在の値を維持する。他人の設定ファイルを読み込んでも、コードの追加や有効化が起きないようにする

## 追加、編集、削除

追加の方法は 2 つ。どちらも Rust 側でヘッダーを検証し、承認を取ってから保存する。コードは実行しない。

- **ファイルから追加:** Rust 側がファイルの選択ダイアログを開き、読む(画面からパスは受け取らない)
- **コードを書いて追加:** 画面のエディターから、コードの文字列を受け取る。最初はヘッダーの雛形を入れておく

追加済みのプラグインは、保存したコピーをエディターで直せる。

### 承認ダイアログ

コードは画面(WebView)を通るので、画面の中の確認では、画面が乗っ取られた場合に承認を偽れる。承認は、**Rust 側が出す OS のダイアログ**(`tauri-plugin-dialog`)で取る。

| 操作 | ダイアログ |
|---|---|
| 追加(ファイル、エディターの両方) | 出す |
| 同じ `id` が既にある状態での追加 | 出す(置き換えであることを示す。保存領域は引き継ぐ) |
| 編集で、`api` か `permissions` が承認済みより増える | 出す |
| 編集で、`id` を変える | 出す(新しい追加として扱う) |
| 編集で、増えない | 出さない |

- ダイアログには、名前、バージョン、`api`(参照と書き込みに分け、削除などは注意を添える)、`permissions` を全件出す。長いときの見え方は、実装で確かめる
- 文言は `native_text.rs` に置く
- 承認済みの範囲は、保存したコードのヘッダーに合わせる。減らして保存した分は、次に増やすときに再び承認が要る

追加した直後は有効にする(全体スイッチがオフなら動かない)。削除では、コードと保存領域を消す。全体スイッチがオフでも、追加と編集はできる。

### エディター

- `CodeMirror 6`(MML のエディターで使用中)に、行番号と JavaScript の色分け(`@codemirror/lang-javascript` を足す)
- 保存すると検証し、ヘッダーの誤りはエディターの下に出す。構文エラーは、実行したときに分かる
- 保存していない変更があるまま閉じるときは、破棄を確認する

## 画面

- 設定に「プラグイン(実験的)」の欄を足す: 全体スイッチ、注意書き、「ファイルから追加」「コードを書いて追加」、一覧(名前、版、作者、権限、有効、編集、削除)。`searchIndex.ts` にも登録する
- ノートとユーザーのメニュー: 有効なプラグインの操作を、区切り線の下に出す
- 投稿欄: `compose` の操作があるときだけ、ボタンを出す
- 通知: 結果の `message` とエラーを出す小さな部品を足す(今は、汎用の通知が無い)
- 実行中は、同じ操作を重ねて押せないようにする
- プラグインから来た文字列は、テキストとして描画する(`{@html}` は使わない)

## コマンドとモジュール

- `src-tauri/src/plugin/`: `manifest.rs`(ヘッダー)、`store.rs`(ファイル)、`runtime.rs`(スレッドと QuickJS)、`host.rs`(中継と権限)、`endpoints.rs`(対応表と禁止リスト)、`dto.rs`
- `commands/plugin.rs`: `get_plugins`、`set_plugins_enabled`、`add_plugin_from_file`、`save_plugin`、`get_plugin_source`、`remove_plugin`、`set_plugin_enabled`、`run_plugin_action`
- 全体スイッチと権限は Rust 側で確かめる。画面の表示だけに頼らない
- エラーは `UiMessage` のコードで返し、文言は `frontend/messages/ja.json` に置く

## エラーの扱い

| 状況 | 動き |
|---|---|
| ヘッダーが不正、大きすぎる | 追加を拒否して理由を出す |
| 構文エラー、例外、未登録の操作 | プラグイン名と例外のメッセージを通知する |
| 上限超過(時間、メモリ、回数) | 中断して、どの上限かを通知する |
| 宣言の無い呼び出し | その呼び出しを例外にする |
| API の失敗 | スクリプトに例外として返す |

途中で中断しても、すでに成功した投稿やリアクションは取り消さない。

`await` の後で中断されると、`rquickjs` は `JobError` を返す。`into_value` で中身を取り出して、理由を判別する。

## ビルドとライセンス

- Android は bindgen(libclang と NDK の sysroot)が要る。検証では `BINDGEN_EXTRA_CLANG_ARGS_<target>` を指定した。`cargo tauri android build` で指定が要るかは未確認。`test.yml`、`release.yml`、`nightly.yml` に反映する
- ライセンス通知の追記が必須。生成の処理はパッケージの直下と `LICENSES/` しか読まないが、`rquickjs-core` と `rquickjs-sys` の直下には本文が無いので、そのままではリリースのビルドが失敗する。`licenses/supplement.json` の `rustTextOverrides` に rquickjs のリポジトリを足し、同梱の QuickJS-NG(MIT、本文は `rquickjs-sys` の `quickjs/LICENSE`)を `components` に足す
- CLAUDE.md に、`plugin/` の説明と Android のビルド手順を足す

## テスト

- Rust: ヘッダーの検証、権限、対応表(禁止リストが呼べないこと、生成した表が定義と一致すること、紛らわしい名前の拒否)、各上限(ループ、`try` で握りつぶすループ、メモリ、API の回数)、全体スイッチがオフのときの拒否、設定のインポートで値が変わらないこと、ホストの API 呼び出し(wiremock)
- Vitest: メニューの出し分け、設定の欄、エディター、戻り値の適用
- 承認ダイアログは差し替えられる形にし、拒否したら何も保存しないこと、出す条件の表のとおりに呼ばれることを Rust のテストで確かめる
- 手動: デスクトップと Android エミュレーターで、追加から実行まで

## 残るリスク

- 画面が乗っ取られた場合、承認済みの `api` の範囲内でコードを書き換えて実行できる。手直しのたびの確認を避けるための妥協
- **QuickJS は wasm のゲストの中で動く**(`2026-12-26-issue-559-plugin-wasm-isolation-design.md`)。QuickJS が乗っ取られても、トークンを持つホストのメモリには届かない。残るのは、wasmi 自体の欠陥と、ホストとゲストの境界の実装ミス(どちらにも、追加の歯止めは無い)
- `notes/create` を宣言したプラグインは、フォロワー限定やダイレクトのノートの内容を、公開で投稿できる。`url:open` は確認画面を通るが、URL に内容を入れて外へ送れる。どちらも、追加の画面の説明に書く
- **禁止リストは、内容の持ち出しを完全には防げない。** 許可した 175 個の本家の実装(2026-12-26 時点の `develop`)を読み、サーバーが引数で決まる相手へ自分で問い合わせるものを調べた(実サーバーでの実行は未確認)。見つかった経路は、`users/show` の `host`(webfinger)、`i/update` の `alsoKnownAs`(webfinger)と `fields` の `https://` の値(リンクの検証)で、読んだ内容を引数に入れると外へ出せる。`host.rs` で `users/show` の `host`(`null` 以外)と `i/update` の `alsoKnownAs`・`fields` を拒否する。形式の検査では、ホスト名のラベルでも運べるので足りない。API の定義を更新するときは、同じ調べをやり直す。それでも、参照できる内容を持つプラグインは、信頼できるものだけを入れる
- 権限の確認はすべて tsumugi 側にある。サーバーから見ると tsumugi のトークンそのものなので、エンジンに欠陥があった場合の歯止めは無い
- Android の armv7 は実行を確かめていない
