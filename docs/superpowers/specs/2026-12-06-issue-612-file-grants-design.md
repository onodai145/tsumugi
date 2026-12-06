# Issue #612 (2/2): WebView から渡される任意のパスを受け取らない

## 目的

WebView(画面側)が乗っ取られても、**利用者が選んでいないファイルを読み書きできない**ようにする多層防御。現状、乗っ取りの入口は見つかっておらず、1 本目(`2026-11-28-issue-612-csp-design.md`)で CSP を入れた。本書は 2 本目で、入口ができた場合の被害を抑える。

守る条件は次のとおり。

- 利用者が、ダイアログ・Android の共有・ファイルマネージャのコピーで選んだファイルにしか、読み書きできない。
- Linux、Windows、macOS、Android の今の操作(添付、保存、設定の入出力、背景、通知音、共有)は変えない。見た目と操作を変えない(macOS の貼り付けを除く)。

## 現状

WebView から渡された任意のパスを、検証せずに読み書きするコマンドが 8 つある。`tauri.conf.json` の CSP で外部への送信は抑えたが、パスの扱いは別問題である。

| コマンド | 引数 | できてしまうこと |
|---|---|---|
| `save_url_to_file` | `url`, `path` | 任意の URL の内容を、任意の場所に書く(最も重い) |
| `export_settings` | `path` | 任意の場所を、設定の JSON で上書きする |
| `upload_file` | `account_id`, `path` | 任意のファイルを、ドライブへ送る |
| `read_attachment_preview` | `path` | 任意のファイル(20 MB まで)を data URL にして読む |
| `read_audio_data_url` | `path` | 同上 |
| `import_background_media` | `path` | 画像・動画と判定されるファイルを、`asset:` で読める場所へコピーする |
| `inspect_settings_file` / `import_settings` | `path` | 任意の場所の設定ファイルを読み込む |

実装は `commands/note.rs`、`commands/mute.rs`、`commands/settings_transfer.rs`。共通の読み書きは `mute.rs` の `read_file_bytes` / `write_file_bytes`(Android では `content://` を `tauri-plugin-fs` で扱う)。

### パスの出どころ

正規のパスの出どころは 3 つである。保存したパスを後で使い直す流れは無い(通知音は data URL、背景はアプリの領域へのコピー、下書きはパスを持たない)。

1. **ダイアログ**: 画面側の `@tauri-apps/plugin-dialog`(`open` / `save`)。権限 `dialog:allow-open` / `dialog:allow-save`。
2. **Android の共有**: `MainActivity.kt` が共有されたファイルを `cacheDir/shared-intents/` へコピーし、JNI(`mobile_intent.rs`)で Rust に渡す。`get_pending_share` で画面が取り出す。
3. **ファイル参照の貼り付け**(デスクトップ、Issue #117): `read_clipboard_files` が `clipboard-rs` でクリップボードのファイル参照を読み、パスを画面に返す。

### 貼り付けの抜け道(spike の結果)

3 を、そのまま「画面が選んだものだけ」にはできない。画面の JavaScript が、クリップボードにファイル参照を書き、`read_clipboard_files` に読ませられるからである。

**Linux**(公開版 0.14.0、WebKitGTK 2.54.3、隔離した X11):

- 利用者の操作(クリックなど)の直後なら、コピーイベントの差し替え、選択したリンクのコピー、`navigator.clipboard.write` のいずれでも、`file:` の参照が書かれ、`read_clipboard_files` がパスを返した。操作が無いときは `NotAllowedError` で拒否された。
- 書かれた内容の WebKit の印(`org.webkitgtk.WebKit.custom-pasteboard-data`)は、画面の JavaScript による書き込みには付いたが、**右クリックの「リンクをコピー」には付かなかった**。印だけでは足りない。
- ブラウザの貼り付けイベントは、ファイル参照を `File` として渡さない(`files` が 0 件、`getData("text/uri-list")` が空。`#117` の 2.52.6 での実測と同じ)。上流の WebKit のバグ 323277(ドラッグ&ドロップで `files` が空になる回帰)の本文に、貼り付けは引き続き拒否するとある。ソースは読んでいない。
- 次の判定で、画面の JavaScript の書き込み(4 通り)と、右クリックの「リンクをコピー」の**すべて**を、持ち主が自分と分かった。外部のツール(`xclip`、`wl-copy`)は、外部と分かった。
  - 現在のクリップボードの持ち主の窓を `gdk_selection_owner_get` で取る。
  - X11 では、外部の窓にも値が返るので、窓の種類が `foreign` でなければ自分のものとみなす。Wayland では、外部なら値が返らない。
  - X11 は隔離した Xvfb、Wayland は X11 の中で動かした sway で試した。試験用の窓(PyGObject と WebKit2 4.1)の中から呼んだ。

**Windows**(Edge 158 / WebView2 ランタイム 158.0.4370.45、仮想マシンの Windows 11):

- `clipboard.write` で `text/uri-list` を書くと拒否された(`Type text/uri-list not supported on write`)。コピーイベント、選択したリンク、右クリックのリンクのコピーのいずれでも、`CF_HDROP` は作られなかった。
- エクスプローラーでコピーした 2 つのファイルを貼り付けると、貼り付けイベントに `File`(名前、サイズ、種類つき)が届いた。
- 仮想マシンの `vdagent` が、クリップボードの持ち主を引き継いだ。持ち主の確認を外す管理ツールの実例である。

**macOS** は未確認(手元に実機が無い)。

## 方針

**画面側は、パスを一切渡さない。パスは Rust 側だけが持つ。** 画面には、ランダムな識別子と表示名だけを返す。

- 読み込みは、Rust が保持する許可の表(`FileGrants`)の識別子で行う。
- 書き込みは、コマンドの中で保存ダイアログを開き、そのまま書く。書き込み先を覚えないので、読み込み用に開いたファイルへの上書きもできない。
- ダイアログは Rust 側で開く。画面側のダイアログの権限は外す。
- ファイル参照の貼り付けは、持ち主がこのアプリ自身なら拒否する(利用者には聞かない)。

## 許可の表(`FileGrants`)

`AppState` に持つ(`Arc<FileGrants>`)。

- 要素: `識別子`(UUID v4)、`場所`(パスまたは Android の `content://`)、`表示名`。
- 登録される場面: Rust が開いたダイアログで利用者が選んだとき、Android の共有を受け取ったとき、貼り付けの確認を通ったとき。
- 有効期間は起動中だけ。上限は 256 件で、古いものから消す。1 つの識別子は何度でも使える(プレビューとアップロード、設定の確認と読み込みで 2 回使うため)。
- 同じ場所を登録し直したときは、新しい識別子を作らず、同じ識別子を返して一番新しい扱いにする。画面が `read_clipboard_files` を繰り返し呼んでも、許可が増えて、利用者が選んだ添付が追い出されないようにするため(実装後のレビューの指摘)。
- 画面に返す型は `GrantedFile { id: String, name: String }`(`camelCase`、`specta::Type`)。

## コマンドの変更

| 今 | 変更後 |
|---|---|
| 画面のダイアログ + `upload_file(account_id, path)` | `pick_attachments() -> Vec<GrantedFile>`、`upload_file(account_id, file_id)` |
| `read_attachment_preview(path)` | `read_attachment_preview(file_id)` |
| `read_clipboard_files() -> Vec<String>` | `read_clipboard_files() -> Vec<GrantedFile>`(持ち主の確認つき) |
| `get_pending_share() -> Option<ShareReceived>`(パスを含む) | `get_pending_share() -> Option<SharedContent { text, files: Vec<GrantedFile> }>`。`ShareReceived`(パスを持つ)は Rust 内部だけで使う |
| 画面のダイアログ + `read_audio_data_url(path)` | `pick_notify_sound() -> Option<String>`(data URL)。`read_audio_data_url` は削除 |
| 画面のダイアログ + `import_background_media(path)` | `pick_background_media() -> Option<BackgroundMedia>` |
| 画面のダイアログ + `export_settings(path)` | `export_settings(suggested_name) -> bool`(保存したら `true`、キャンセルなら `false`。名前は日付入りの提案で、Rust 側でファイル名だけに整える) |
| 画面のダイアログ + `inspect_settings_file(path)` と `import_settings(path)` | `pick_settings_import() -> Option<SettingsImportPick { file, preview }>`、`import_settings(file_id)`。`inspect_settings_file` は削除 |
| 画面のダイアログ + `save_url_to_file(url, path)` | `save_url_to_file(url, suggested_name) -> bool` |

パスを受け取る古い形は、すべて削除する。`capabilities` から `dialog:allow-open` と `dialog:allow-save` を外す(プラグイン自体は Rust から使うので残す)。

### ダイアログ

- `tauri-plugin-dialog` の Rust の API(`FileDialogBuilder`)の `blocking_*` を、非同期のコマンドの中で直接呼ぶ(プラグイン自身のコマンドと同じ)。ダイアログが開いている間、非同期の作業用スレッドを 1 本使う。デスクトップでは親の窓を指定する。
- フィルターは今のとおり。**添付にはフィルターを付けない**(Android で写真ピッカーに飛ばされ、元のファイル名を失うため。`ComposeBar.svelte` の既存の注意書きのとおり)。
- 表示名は `app.path().file_name()`(Android では ContentResolver が本来の名前を返す)。

### 保存系の順番

- **`save_url_to_file`**: 保存ダイアログ → `fetch_guarded_bytes` で取得 → 書き込み。キャンセルなら通信しない。取得に失敗したらファイルを作らない。`suggested_name` は、Rust 側でファイル名だけに整える(区切り文字と制御文字を除き、128 文字かつ 255 バイトまで。短い拡張子は残す。空なら `download`)。
- **`export_settings`**: 保存ダイアログ → 書き出し。
- **`import_settings(file_id)`**: もう一度ファイルを読み、今と同じ検証をしてから読み込む。確認から読み込みの間にファイルが変わっても、読み込む中身を検証する。

## ファイル参照の貼り付け

対象は `read_clipboard_files` だけ。文字と画像の貼り付け(`read_clipboard_text` / `read_clipboard_image`)は、画面が書いた内容を読み返すだけで、ファイルを読めないので変えない。

**このアプリは、ファイル参照をクリップボードに書かない。したがって、このアプリ自身が書いたファイル参照は、確認せずにすべて拒否してよい。**

| OS | 判定 |
|---|---|
| Linux(X11 / Wayland) | 持ち主の窓が、このプロセスのもの(`foreign` でない)なら拒否。WebKit の印が付いていても拒否 |
| Windows | `GetClipboardOwner` のプロセスが、このアプリ自身またはその子孫(WebView2)なら拒否。画面が `CF_HDROP` を書けないことは Edge で確認済みで、これは念のため |
| macOS | 確認ダイアログ(ファイルの場所を表示。OK で登録)。未確認のため。確かめられたら外す |

順番は次のとおり。

1. 持ち主を確認する(自分なら、空を返して終了)
2. ファイル参照を読む
3. **もう一度、持ち主を確認する**(自分なら、読んだ結果を捨てて空を返す)

1 と 2 の間に画面が書き込んでも、3 で「自分」と分かる。Linux の GTK の呼び出しはメインスレッドで行う(`run_on_main_thread`)。

登録するのは、次をすべて満たすパスだけ。

- `file:` の URI、または絶対パス(UNC は今のとおり除外)
- 存在する通常のファイル(ディレクトリ、デバイス、`/proc` の類は除く)
- 1 回の貼り付けで 16 件まで

拒否したときは、利用者にエラーを見せず、「ファイルがない」(空の一覧)として扱う。画像、文字の貼り付けに自然に進む。ログには拒否したことだけを残し、パスは書かない。

## エラー

| 状況 | 扱い |
|---|---|
| ダイアログをキャンセル | エラーにせず、`None` / `false` |
| 識別子が見つからない(未登録、上限で消えた) | `Error::Invalid("FILE_NOT_GRANTED")`。画面は「ファイルを選び直してください」と表示 |
| 登録後に、ファイルが消えた、読めない | 既存の読み込み失敗と同じ。**メッセージにフルパスを含めず、表示名だけにする** |

画面にフルパスを渡さないので、エラー文にもパスを混ぜない(今の `cannot read file {path}` を直す)。

## Android

- 選択: ダイアログのプラグインが返す `content://` の文字列を、識別子の裏にそのまま持つ。読み書きは既存の `read_file_bytes` / `write_file_bytes`。
- 共有: Kotlin は変更しない。`cacheDir` のパスを `get_pending_share` の中で識別子に変える。
- ファイル参照の貼り付けは、今のまま空を返す。

## 画面側

- `ComposeBar.svelte` の添付は、`path` の代わりに `id` と `name` を持つ。下書きは、もともとパスを持たない。
- `@tauri-apps/plugin-dialog` の呼び出し(`ComposeBar.svelte`、`store.svelte.ts`、`SettingsImport.svelte`、`SettingsTransfer.svelte`、`mediaDownload.ts`)をすべてなくす。
- 型は `cargo test`(`generates_frontend_bindings`)で再生成される。

## 効果と限界

**防げる:** 画面が、パスを指定して任意のファイルを読み書きすること。ダイアログは利用者が操作するので、利用者が選んでいないファイルは対象にならない。

**防げない(残るリスク):**

- 乗っ取られた画面は、ダイアログを開かせることはできる。選ぶのは利用者。
- 保存ダイアログでは、画面が提案するファイル名が見える。保存先は利用者が選ぶ。
- **`read_clipboard_files` は、利用者が貼り付けなくても、画面がいつでも呼べる。** 乗っ取られた画面が呼び続けると、利用者がファイルマネージャでコピーしたファイル(持ち主は外部)を許可でき、プレビューやアップロードで読める。任意のパスを読めた変更前よりは大幅に狭いが、「貼り付けの操作をしたとき」には限定できていない。限定するには、ウィンドウのフォーカスの確認か、貼り付けのキー操作の検知が要る(今回は入れていない)。
- クリップボードの管理ツール(仮想マシンの `vdagent` など)が、画面の書いた内容を引き継ぐと、持ち主の確認をすり抜けうる。Linux は印の確認を併用するが、ツールが印を保つかは未確認。
- macOS の確認ダイアログは、利用者が OK を押せば登録される。
- Windows の「子孫」の判定は、WebView2 のプロセスの構成に依存する。

## テスト

| 対象 | 内容 |
|---|---|
| `FileGrants` | 登録、引き当て、上限で古いものが消える、未登録の識別子の拒否 |
| 貼り付けの判定 | 持ち主の状態(自分、外部、なし)ごとに受け入れるか捨てるかを返す純粋な関数を、表で試す |
| 登録の条件 | 通常ファイルのみ、16 件まで、ディレクトリとデバイスの拒否(既存の `file_uris_to_paths` のテストに足す) |
| 名前の整形 | 区切り文字、制御文字、長さ(128 文字かつ 255 バイト。短い拡張子は残す)、空 |
| 抜けの再発防止 | 生成された TypeScript で、コマンドが `path` の名前の文字列引数を持たないこと(`generates_frontend_bindings` に足す) |
| 権限 | 権限の設定に `dialog:allow-open` と `dialog:allow-save` が無いこと(`csp_config.rs` と同じ流儀) |
| フロント(Vitest) | `ComposeBar` などが、識別子と表示名だけを扱うこと。`commands` のモックを直す |
| E2E(Linux) | 画面の JavaScript がクリップボードに `file:` の参照を書き、`read_clipboard_files` が空を返すこと |

E2E には、ネイティブのダイアログを操作する手段が無い。ダイアログを通る経路は、下の受け入れ確認で見る。

## 受け入れ確認

| OS | 確認すること |
|---|---|
| Linux | 添付ボタン、Thunar からの貼り付け、画面が書いた参照の拒否、保存、設定の書き出しと読み込み、背景、通知音 |
| Windows(仮想マシン) | 添付、エクスプローラーからの貼り付けが弾かれないこと、画面が `CF_HDROP` を書けないこと(WebView2 のリモートデバッグ経由) |
| Android(エミュレーター) | 添付(SAF)、共有(`adb` の `ACTION_SEND`)、保存、設定の書き出しと読み込み |
| macOS | 確認できない。CI でビルドが通ることまで。確認ダイアログは未確認と明記する |

## 文書

`CLAUDE.md` に、「コマンドは画面からパスを受け取らない。ファイルは `FileGrants` の識別子で扱う」という規則を足す。利用者向けの文書は、操作が変わらないので更新しない。

## 範囲外

- 文字と画像の貼り付け、`upload_bytes`、`fetch_url_bytes`。
- Android のファイル参照の貼り付け(無い)。
- ドラッグ&ドロップ(アプリに無い)。

## 計画で決めること

- `@tauri-apps/plugin-dialog` のパッケージを消すか(約 50 のテストが `vi.mock` で参照している)。権限だけ外して残す手もある。
- `gtk`(0.18 系、`Cargo.lock` に既にある)と、Windows の API の直接の依存を足す形。
- クリップボードの読み取りを `clipboard-rs` のまま続けるか。

## 参考

- spike の方法: 試験用の窓(PyGObject、WebKit2 4.1)で、隔離した X11 と、X11 の中で動かした sway を使った。Windows は、仮想マシンで Edge と PowerShell を使った。実装後は、tsumugi 本体で同じ確認を行う。
- 上流: WebKit のバグ 323277(<https://bugs.webkit.org/show_bug.cgi?id=323277>)。
- 1 本目: `docs/superpowers/specs/2026-11-28-issue-612-csp-design.md`。
- ファイル参照の貼り付けの設計: `docs/superpowers/specs/2026-10-06-clipboard-paste-files-design.md`。
