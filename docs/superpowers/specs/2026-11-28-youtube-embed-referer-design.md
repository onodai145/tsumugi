# Linux の埋め込みプレイヤーで YouTube を再生する

## 目的

Linux のビルド版で、URL プレビューの埋め込みプレイヤーから YouTube を再生できるようにする。ほかの埋め込みと、ほかの OS の挙動は変えない。

## 現状と原因

- 再生ボタンを押すと、プレイヤーに「動画プレーヤーの設定エラー(エラー 153)」が出る。
- ビルド版のオリジンは `tauri://localhost` で、iframe の読み込みに Referer が付かない(ローカルのサーバーで受けて確認)。`cargo tauri dev`(`http://127.0.0.1:5173`)では Referer が付き、再生できる。
- YouTube は、埋め込みプレイヤーを使う側に `HTTP Referer` での識別を求めている。WebView を使うアプリでは Referer が空になるので、アプリ側で設定する、とある([Required Minimum Functionality](https://developers.google.com/youtube/terms/required-minimum-functionality))。指定の形は、アプリの ID をホストにした `https` の URL。
- ニコニコ動画、Spotify(試聴)、SoundCloud は、Referer が無くても再生できた。
- ページの JavaScript は `Referer` を設定できない([禁止ヘッダー](https://fetch.spec.whatwg.org/#forbidden-request-header))。`referrerpolicy`、URL の `origin` / `widget_referrer`、`sandbox` を外す、`srcdoc` で包む、は、どれもエラー 153 のままだった。

## 方針

WebKitGTK の web extension(WebProcess に読み込むライブラリ)で、YouTube の埋め込みページへのリクエストに Referer を足す。送信前のリクエストのヘッダーは、[`WebKitWebPage::send-request`](https://webkitgtk.org/reference/webkit2gtk-web-extension/stable/signal.WebPage.send-request.html) で変更できる。

使い捨ての試作(開発用の置き場所から読み込み、埋め込みを iframe に直接入れた)で、次を確認した。

- iframe の読み込みにも `send-request` が呼ばれ、足した Referer がサーバーに届く。
- `youtube.com` と `youtube-nocookie.com` の埋め込みが再生できる。拡張なしではエラー 153。
- 埋め込みページの `document.referrer` にも同じ値が入る。

### 採らない案

- **外部ブラウザで開く**: 一番簡単だが、アプリ内で再生できない。下の「止める条件」に当たった場合の代替にする。
- **ローカルの中継ページ**: 再生できることは確認したが、待ち受けが増え、送る Referer が YouTube の指定する形にならない。
- **`https` の中継ページを公開する**: 見る動画の ID が公開先に渡り、公開先に依存する。
- **アプリ全体を `http` で配信する**: アプリのオリジンと安全の前提が変わる。

## 設計

### 拡張(`src-tauri/webext/`)

- C で書く。依存は `webkit2gtk-web-extension-4.1`(`libwebkit2gtk-4.1-dev` に含まれる想定。CI で確かめる)。
- 対象は、URL が次のどちらかで始まるリクエストだけ。
  - `https://www.youtube.com/embed/`
  - `https://www.youtube-nocookie.com/embed/`
- Referer が**無いときだけ** `https://com.onodai.tsumugi` を足す。ある場合は変えない(`cargo tauri dev` では何も起きない)。
- ほかのリクエストには触れず、ログも出さない(URL を残さないため)。
- 判定は別ファイル(`referer_match.c` / `.h`)にして、テストできるようにする。
- 信頼できない内容を描画するプロセスに読み込むので、公開するシンボルは入口だけ(`-fvisibility=hidden`)、遅延解決はしない(`BIND_NOW`)、使わないライブラリはリンクしない(`--as-needed`)。テストで公開シンボルと `BIND_NOW` を確かめる。

### ビルド(`src-tauri/build.rs`)

- ターゲットが Linux のときだけ、`tauri_build::build()` の**前**に、拡張を `src-tauri/webext/dist/libtsumugi_webext.so` にビルドする。`dist/` は git の対象外。
- 判定には環境変数 `CARGO_CFG_TARGET_OS` を使う。`cfg!(target_os)` はビルドする側の OS を指すので、Linux 上の Android のクロスビルドで拡張をビルドして失敗する。
- 内容が変わらなければ書き換えない(`tauri-build` がこのファイルの変更で `build.rs` を走り直させるため)。書き換えるときは、一時ファイルから rename し、時刻を C のソースにそろえる(ビルド中の時刻のままだと、次のビルドがもう 1 回走る)。
- `rerun-if-changed`(C のファイル)と `rerun-if-env-changed`(`CC`、`CFLAGS` とそのターゲット別の名前、`LDFLAGS`、`PKG_CONFIG`、`PKG_CONFIG_PATH`)を指定する。
- コンパイラと `CFLAGS` は `cc` クレートに決めさせ(`CC_<target>` や配布側の強化オプションを拾う。最適化とデバッグ情報は固定)、`LDFLAGS` も渡す。依存のフラグは `pkg-config`。失敗したらビルドを失敗にする(拡張の無い配布物を黙って作らない)。
- ターゲットが Android・macOS・Windows の場合は何もしない。

### 同梱とウィンドウ(`src-tauri/tauri.linux.conf.json`)

- `bundle.resources` で、`webext/dist/libtsumugi_webext.so` の 1 ファイルだけをリソースの `webext/` に入れる。ディレクトリごとは指定しない。WebKit は置き場所の拡張をすべて読み込むので、古いビルドの `.so` が配布物に混ざらないようにするため。
- web extension の置き場所は、WebView を作る前に指定する必要がある(wry は WebView の生成前に設定する)。そのため Linux だけ、メインウィンドウを `"create": false` にし、`setup` の中(ログの登録の直後)で `WebviewWindowBuilder::from_config(...).extensions_path(...)` を使って作る。
- `tauri.linux.conf.json` の `windows` は本体の配列を置き換えるので、本体の設定に `"create": false` を足しただけの内容にする。ずれはテストで検出する。
- 置き場所は `resource_dir()/webext` だけを使う。環境変数などでの差し替えはできないようにする。
- `.so` が無い場合は、警告をログに出し(ロガーが無いリリースビルドでは stderr に出し)、拡張なしでウィンドウを作る(起動は止めない。YouTube は今と同じくエラーになる)。

### 配布

`release.yml` の Linux は deb、rpm、AppImage を作る。AUR の 2 つの PKGBUILD は AppImage を展開して `/opt` に置き、中の `AppRun` を起動する。どれもリソースとして `.so` が入る想定で、検証で確かめる。

本ブランチと CSP のブランチ(Issue #612)が両方入ると、CSP 側のテスト `platform_configs_do_not_override_security` が `tauri.linux.conf.json` も読む。このファイルに `app.security` を書かないので、テストは通る。

## テスト

- **判定**: Rust のテストから `referer_match.c` をコンパイルして実行する(Linux のみ)。足すのは 2 つの接頭辞で Referer が無い場合だけで、すでにある場合と、`http:`、`/watch`、`youtube.com`(`www` なし)、`www.youtube.com.example`、`example.com/https://www.youtube.com/embed/` は一致しない。
- **設定のずれ**: `tauri.linux.conf.json` の `windows[0]` が、本体の `windows[0]` に `create: false` を足したものと等しいこと。
- **E2E**: 既存のスクリプトが、ウィンドウをコードで作る形でも通ること。YouTube の再生は外部のサービスに依存するので、自動テストには入れない。

## 検証

**最初の作業で AppImage を確かめる。** AppImage の中の WebProcess が、同梱した拡張を読み込めるかは未確認で、この方式の一番の不確定要素。

- **止める条件**: AppImage で読み込めず、拡張や設定の小さな変更で直らない場合は、実装を止めて相談する(代替は「外部ブラウザで開く」)。
- 実際の URL プレビューのカードから、YouTube の再生を確認する(`cargo build` のバイナリと AppImage)。音と全画面表示も確かめる。
- **AUR と同じ配置**を、独立した項目として確かめる。AppImage を展開し、展開先の `AppRun` から起動して、拡張が読み込まれること(AppImage をそのまま実行する場合と、`resource_dir()` の解決が違う可能性がある)。
- deb は、展開して `.so` の位置を確かめる(インストールはしない)。
- ほかの埋め込み(ニコニコ動画など)が変わらないこと、IME の変換中の表示(Issue #10 の対応)が効くこと、二重起動でウィンドウが前面に出ることを確かめる。ウィンドウの作り方を変えるため。
- `cargo tauri dev` で起動できること。
- Android と Windows はビルドの設定を変えないので、CI のビルドで確かめる。

## 効果と限界

- 対象は Linux だけ。macOS も `tauri://` で配信するので同じ不具合が考えられるが、同じ方法は使えず、未確認。
- YouTube には、埋め込み元が tsumugi であること(アプリの ID)が伝わる。動画を見る人の情報は足さない。
- YouTube 側の要件が変われば、再び再生できなくなる可能性がある。
- 年齢制限など、埋め込み自体が許可されていない動画は再生できない。
- Windows と Android で今 YouTube が再生できるかは確かめておらず、本書では変えない。CI のビルドは、これらがビルドできることだけを確かめる。
- web extension の API は 4.1(GTK3)のもの。将来 WebKitGTK 6.0 に移る場合(Tauri v3 など)は、移植が要る。
- AppImage と、それを展開する AUR の 2 つのパッケージは、本書の変更を入れても YouTube を再生できない(Arch Linux で確認。下の検証結果)。直すのは本書の範囲外。

## 文書

- `docs/guide/user-guide.md`: Linux では、YouTube の埋め込みを再生するため、アプリの ID を Referer として YouTube に送ること。
- `CLAUDE.md`: web extension の場所、Linux だけメインウィンドウをコードで作ること、対象の URL。

## 参考

- YouTube: https://developers.google.com/youtube/terms/required-minimum-functionality
- WebKitGTK: https://webkitgtk.org/reference/webkit2gtk-web-extension/stable/signal.WebPage.send-request.html
- Tauri `extensions_path`: https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindowBuilder.html#method.extensions_path

## 検証結果(2026-11-28、Arch Linux、WebKitGTK 2.54.3)

ローカル翻訳を外した構成(`--no-default-features --features custom-protocol`、開発モードの確認は `--no-default-features`)で、仮想ディスプレイと使い捨ての Misskey を使った。

### 拡張の読み込みと YouTube の再生

| 起動した配置 | 拡張の読み込み | URL プレビューのカードから再生 |
|---|---|---|
| `cargo build` のバイナリ | 読み込まれた | 再生できた |
| deb と同じ配置(リリースビルドを `usr/bin` と `usr/lib/tsumugi/webext` に置いた) | 直接は調べていない(再生できたので、読み込まれている) | 再生できた |
| リリースの AppImage | 読み込まれた(マウント先の `usr/lib/tsumugi/webext/`) | エラー 153 は出ないが、画面は黒いまま |
| AppImage を展開した `AppRun`(AUR と同じ) | 読み込まれた | 同上 |

- 止める条件(AppImage で拡張を読み込めない)には当たらなかった。
- 黒いままなのは本書の変更が原因ではない。公開中の 0.13.1 の AppImage(SHA-256 が PKGBUILD と一致)も、GStreamer のプラグインを 1 つも含まず、H.264・VP9・AAC・Opus のどれも `canPlayType` が空で、MediaSource も非対応だった。システムのプラグインの場所を `GST_PLUGIN_SYSTEM_PATH_1_0` で指定しても変わらなかった。ほかのディストリビューションは確かめていない。
- Tauri には、AppImage にメディア用のファイルを含める設定 [`bundleMediaFramework`](https://v2.tauri.app/distribute/appimage/) がある(未検証)。
- deb は、中に `.so` があることを確かめた(インストールはしていない)。
- `--debug` の AppImage は起動時に panic する(デバッグビルドだけの型の書き出しが、読み取り専用のマウントに書こうとする)。本書の変更とは無関係なので、リリースビルドで確かめた。

### そのほか

- `.so` を外して起動すると、警告(`web extension not found; YouTube embeds will not play`)を出して起動した。デバッグビルドはログに、ファイルログを有効にしていないリリースビルドは stderr に出る。
- ニコニコ動画の埋め込みは、カードから再生できた。
- `cargo tauri dev`: オリジンは `http://127.0.0.1:5173` のままで、画面が出て、拡張も読み込まれた。ビルドの繰り返しはなかった。
- E2E: `e2e` 6/6、`e2e:mobile` 6/6、`e2e:scheduled` 1/1、`e2e:scheduled-restart` 2/2、`e2e:persistence` 2/2。
- 変更の無いビルドを 3 回繰り返して、どれも `Fresh`。
- `webext/dist/` が無い状態で、Android(x86_64)の `cargo check --lib` が成功し、`dist/` は作られなかった。

### 確かめていないもの

- 音が出ること、全画面表示、IME の変換中の表示(Issue #10)、二重起動で既存のウィンドウが前面に出ること。
- rpm(バンドルに非常に時間がかかり、中断した)。
- deb と rpm を実際にインストールした状態、CI(Ubuntu)でビルドした配布物。
- macOS、Windows と Android の実行(ビルドは CI で確かめる)。

### レビュー後の修正(2026-11-29)

拡張のコンパイル(`cc` クレート、公開シンボルの制限、`BIND_NOW`、`--as-needed`)と `dist/` への置き方を直した。上の表と E2E の結果は、直す前の拡張で確かめたもの(E2E は、下の「`main` の取り込み後」で、直した後の拡張でも流した)。直した直後に確かめたのは次のとおり。

- Rust のテスト 1445 件成功(93 件はスキップ)。clippy は翻訳を外した構成で、`dead_code` と `unused_imports` を除いて指摘なし。整形、Android(x86_64)の `cargo check` も成功。
- リリースビルドで、URL プレビューのカードから YouTube を再生できた。
- `LDFLAGS` と `CFLAGS` が反映される。`dist/` を消した後と、C のソースを変えた後の 2 回目のビルドが `Fresh`。
- AppImage と、それを展開した配置での読み込みは、直した後には確かめていない。

### `main` の取り込み後(2026-11-29)

CSP の設定(Issue #612、PR #722)を含む `main` を取り込んだ状態で確かめた。

- Rust のテスト 1454 件成功(93 件はスキップ)。clippy(上と同じ構成)と整形は指摘なし。
- リリースビルドで、URL プレビューのカードから YouTube を再生できた。画面のオリジンは `tauri://localhost`、CSP の違反は 0 件。同じビルドで、CSP が適用されている(インラインスクリプトが実行されない)ことも確かめた。
- E2E(`--no-default-features --features custom-protocol` のデバッグビルド): `e2e` 7/7、`e2e:mobile` 6/6、`e2e:scheduled` 1/1、`e2e:scheduled-restart` 2/2、`e2e:persistence` 2/2、`e2e:column-edit` 1/1、`e2e:ng-restart` 2/2、`e2e:server-mute-restart` 3/3。

