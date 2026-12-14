# プラグイン機能(実験的)の設計 (Issue #559)

## 目的

利用者が書いた小さなスクリプトで、tsumugi の操作を増やせるようにする。まず自分用で、いずれ共有もしたい。そのため、権限と隔離は最初から入れ、配布の仕組みと API の固定は後回しにする。

本家 Misskey の AiScript プラグインとは互換を持たせない。

## 範囲

### この段階で作るもの

- 利用者が押したときに動く操作の追加: ノートのメニュー、ユーザーのメニュー、投稿欄
- プラグインの追加(ファイルを選ぶ)、有効・無効、削除、権限の承認
- 実験的機能の全体スイッチ(初期値はオフ)
- デスクトップ(Linux / Windows / macOS)と Android

### 作らないもの

- キーボードショートカットへの割り当て(次の段階。キー設定の保存形式の変更が要る)
- 自動化(ノートや通知の到着で動く処理)、表示の書き換え、独自カラム
- 任意の外部通信(Webhook など)
- 実行中の対話(確認や入力のダイアログ)
- 配布の仕組み、API の互換の保証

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
{ "id": "copy-quote", "name": "引用形式でコピー", "version": "1.0.0",
  "permissions": ["clipboard:write"],
  "actions": [{ "id": "copy", "on": "note", "label": "引用形式でコピー" }] }
*/
tsumugi.action("copy", async ({ note }) => {
  return { clipboard: "> " + (note.text ?? ""), message: "コピーしました" };
});
```

| 項目 | 内容 |
|---|---|
| `id` | `^[a-z0-9][a-z0-9-]{0,63}$`。ファイル名に使うので、この形以外は拒否する |
| `name` / `version` / `description` / `author` | 文字列。`id`、`name`、`version` は必須 |
| `permissions` | 下の一覧の名前。知らない名前があれば追加を拒否する |
| `actions` | 16 個まで。`on` は `note` / `user` / `compose` |

メニューはヘッダーだけから組み立てる。追加や一覧の表示では、コードを実行しない。

## スクリプトから使える API

### 入力と戻り値

`tsumugi.action(id, handler)` で登録する。`handler` は `{ note }`、`{ user }`、`{ compose: { text, cw } }` のどれかを受け取る。戻り値(すべて省略可)は次のとおり。

| 戻り値 | 動き | 権限 | 上限 |
|---|---|---|---|
| `message` | 画面の通知に出す | 不要 | 500 文字 |
| `clipboard` | Rust 側でクリップボードに書く(`tauri-plugin-clipboard-manager`。Android も対応) | `clipboard:write` | 64 KiB |
| `openUrl` | URL を見せて確認してから、OS のブラウザで開く。`http` / `https` だけ | `url:open` | 2048 文字 |
| `compose` | 投稿欄の本文と CW を置き換える(`compose` の操作だけ) | 不要 | 64 KiB |

権限の無い戻り値が 1 つでもあれば、何も適用せずにエラーにする。

### ホストの関数

| 関数 | 権限 |
|---|---|
| `tsumugi.notes.get(noteId)` | `notes:read` |
| `tsumugi.users.get(userId)` | `users:read` |
| `tsumugi.notes.create({ text, cw, visibility, localOnly, replyId, renoteId })` | `notes:write` |
| `tsumugi.reactions.create(noteId, reaction)` | `reactions:write` |
| `tsumugi.storage.get(key)` / `set(key, value)` | 不要(プラグインごとに 64 KiB まで) |

- 任意のエンドポイントを呼ぶ関数は作らない
- `notes.create` の `visibility` は必須にする(既定値で意図せず公開しない)
- アカウントは、操作を押したカラム(投稿欄では選択中の投稿アカウント)に固定する。スクリプトは選べない
- トークンはスクリプトに渡さない

### ノートとユーザーの形

`domain::Note` / `User` は直接渡さず、専用の型に詰め替える(`mcp/dto.rs` と同じ考え方)。内部の型を変えても、プラグインが壊れないようにする。

- ノート: `id`、`url`、`createdAt`、`text`、`cw`、`visibility`、`localOnly`、`replyId`、`renoteId`、`renote`(1 階層)、`tags`、`files`(`url`、`name`、`type`、`isSensitive`)、`user`
- ユーザー: `id`、`username`、`host`、`name`、`url`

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
| ホストの API 呼び出し | 10 回(うち `notes.create` と `reactions.create` は合わせて 3 回) |

- 全体スイッチのオフと、プラグインの無効化・削除では、実行中の呼び出しも中断する

## 保存

- コード: `app_data_dir/plugins/<id>.js`
- 保存領域: `app_data_dir/plugins/<id>.storage.json`
- 状態: `SettingsData.plugins`(全体の有効、各プラグインの有効と承認した権限)。`SettingsStore` の更新は `update` を通し、`update_ops` のテストに足す
- 設定のエクスポートには含めず、インポートでは現在の値を維持する。他人の設定ファイルを読み込んでも、コードの追加や有効化が起きないようにする

## 追加と削除

1. 追加を押すと、Rust 側がファイルの選択ダイアログを開く(画面からパスは受け取らない)
2. Rust がファイルを読んでヘッダーを検証し、内容を保持したまま、名前、版、権限を画面に返す
3. 利用者が承認すると、保持していた内容を保存する(読み直さないので、途中で差し替えられない)
4. 同じ `id` があれば置き換えになる。権限をもう一度見せ、保存領域は引き継ぐ

追加した直後は有効にする(全体スイッチがオフなら動かない)。削除では、コードと保存領域を消す。

## 画面

- 設定に「プラグイン(実験的)」の欄を足す: 全体スイッチ、注意書き、追加ボタン、一覧(名前、版、作者、権限、有効、削除)。`searchIndex.ts` にも登録する
- ノートとユーザーのメニュー: 有効なプラグインの操作を、区切り線の下に出す
- 投稿欄: `compose` の操作があるときだけ、ボタンを出す
- 通知: 結果の `message` とエラーを出す小さな部品を足す(今は、汎用の通知が無い)
- 実行中は、同じ操作を重ねて押せないようにする
- プラグインから来た文字列は、テキストとして描画する(`{@html}` は使わない)

## コマンドとモジュール

- `src-tauri/src/plugin/`: `manifest.rs`(ヘッダー)、`store.rs`(ファイル)、`runtime.rs`(スレッドと QuickJS)、`host.rs`(ホストの関数と権限)、`dto.rs`
- `commands/plugin.rs`: `get_plugins`、`set_plugins_enabled`、`pick_plugin`、`install_plugin`、`remove_plugin`、`set_plugin_enabled`、`run_plugin_action`
- 全体スイッチと権限は Rust 側で確かめる。画面の表示だけに頼らない
- エラーは `UiMessage` のコードで返し、文言は `frontend/messages/ja.json` に置く

## エラーの扱い

| 状況 | 動き |
|---|---|
| ヘッダーが不正、大きすぎる | 追加を拒否して理由を出す |
| 構文エラー、例外、未登録の操作 | プラグイン名と例外のメッセージを通知する |
| 上限超過(時間、メモリ、回数) | 中断して、どの上限かを通知する |
| 権限の無い呼び出し | その呼び出しを例外にする |
| API の失敗 | スクリプトに例外として返す |

途中で中断しても、すでに成功した投稿やリアクションは取り消さない。

`await` の後で中断されると、`rquickjs` は `JobError` を返す。`into_value` で中身を取り出して、理由を判別する。

## ビルドとライセンス

- Android は bindgen(libclang と NDK の sysroot)が要る。検証では `BINDGEN_EXTRA_CLANG_ARGS_<target>` を指定した。`cargo tauri android build` で指定が要るかは未確認。`test.yml`、`release.yml`、`nightly.yml` に反映する
- ライセンス通知の追記が必須。生成の処理はパッケージの直下と `LICENSES/` しか読まないが、`rquickjs-core` と `rquickjs-sys` の直下には本文が無いので、そのままではリリースのビルドが失敗する。`licenses/supplement.json` の `rustTextOverrides` に rquickjs のリポジトリを足し、同梱の QuickJS-NG(MIT、本文は `rquickjs-sys` の `quickjs/LICENSE`)を `components` に足す
- CLAUDE.md に、`plugin/` の説明と Android のビルド手順を足す

## テスト

- Rust: ヘッダーの検証、権限、各上限(ループ、`try` で握りつぶすループ、メモリ、API の回数)、全体スイッチがオフのときの拒否、設定のインポートで値が変わらないこと、ホストの API 呼び出し(wiremock)
- Vitest: メニューの出し分け、設定の欄、戻り値の適用
- 手動: デスクトップと Android エミュレーターで、追加から実行まで

## 残るリスク

- **QuickJS の脆弱性の履歴は未調査。** C で書かれ、トークンを持つプロセス内で動く。他人のプラグインを正式に扱う前に、調査と、別プロセスへの分離の検討を必須にする
- `notes:write` を持つプラグインは、フォロワー限定やダイレクトのノートの内容を、公開で投稿できる。`url:open` は確認画面を通るが、URL に内容を入れて外へ送れる。どちらも、権限の説明に書く
- Android の armv7 は実行を確かめていない
