# 配布物に第三者ライセンスの通知を含める(Issue #747) 設計

## 目的

配布しているどの形(Windows、macOS、Linux、Android、AUR のソースビルド)でも、アプリの「About」から、第三者の部品のライセンス通知と tsumugi の `LICENSE` を読めるようにする。依存を更新しても、通知が古くならないようにする。

法的に十分かどうかの判断は、この設計の範囲外。ここで決めるのは、何を集めて、どう配布物に入れるかである。

## 範囲

対象:

- Rust クレート
- フロントの成果物に実際に入る npm パッケージ
- Android の Gradle の依存
- 依存解決に出てこない部品(絵文字画像、C/C++ の取り込み、`libc++_shared.so` など)

対象外:

- AppImage に同梱するシステムのライブラリ(#748)
- 実行時にダウンロードするもの(VOICEVOX CORE、ONNX Runtime、PLaMo のモデル)。取得時の同意の画面が別にある
- インストーラーのライセンス表示画面、deb / rpm の `/usr/share/doc` への配置

## 決定事項

通知は、**ビルドのたびに生成する**。生成物はコミットしない。例外は Android の Gradle の依存の一覧で、これはコミットする(理由は下の「3. Android の依存」)。

- リリース時の CI だけで生成する案は、AUR のソースビルド(`tsumugi`、`tsumugi-git`)に通知が入らないので採らない。
- 生成物をコミットする案は、依存を更新する PR のたびに作り直しが必要になるので採らない。

表示はアプリ内の画面に一本化する。インストーラーを持たないポータブル版と APK も、同じ方法で足りる。

## 構成

### 本文の規則

Rust と npm の本文は、**パッケージに入っているファイルをそのまま載せる。なければ、リポジトリに置いた差し替えを使う。どちらもなければ、ビルドを失敗させる。**

- 載せるファイルは、パッケージの直下の `LICENSE*`、`LICENCE*`、`COPYING*`、`NOTICE*`、`COPYRIGHT*`、`UNLICENSE*`、`*-LICENSE*`(`MIT-License.txt` など)の全部。`LICENSES/` ディレクトリは中のファイル。ソースコードや設定の拡張子のファイルは除く。Cargo の `license-file` が指すファイルも含める。
- 差し替えは `licenses/supplement.json` に書く。Rust は `rustTextOverrides`(キーはリポジトリの URL。同じリポジトリの複数のクレートと、バージョンの更新に追従する)、npm は `npmTextOverrides`(キーはパッケージ名)。本文は `licenses/overrides/` にコミットし、取得元を `licenses/overrides/README.md` に書く。
- 差し替えは、パッケージにファイルがないときだけ使う。
- 標準の本文(権利者名が空欄のもの)には置き換えない。
- リポジトリにも使える本文がないもの(`madsmtm/objc2` は本文を配布していない。`jhheider/pdcst` の `wsola` は MIT と宣言しているが、リポジトリの `LICENSE` は Apache-2.0)は、公開されたクレートの宣言に従って MIT とし、著作権者の行がない MIT の許諾文(`licenses/overrides/MIT-without-holder.txt`)を使う(2026-12-05 に利用者が承認)。`objc2` の選べるクレートも MIT を選ぶ。
- 例外は Android の依存(下の「3.」)と、パッケージでないもの(下の「4.」)。

### 1. Rust の通知(`cargo-about`)

- `beforeBuildCommand` から、フロントのビルドの前に実行する。呼び出しは、今と同じ `pnpm --dir ../frontend …` の形にする(`beforeBuildCommand` の実行ディレクトリに依存する相対パスを増やさない)。
- 全配布物のターゲットをまとめて、1 つの出力を作る。ビルド中のターゲットは調べない。
  - Linux: `x86_64-unknown-linux-gnu`、`aarch64-unknown-linux-gnu`
  - Windows: `x86_64-pc-windows-msvc`
  - macOS: `x86_64-apple-darwin`、`aarch64-apple-darwin`
  - Android: `aarch64-linux-android`、`armv7-linux-androideabi`、`i686-linux-android`、`x86_64-linux-android`
- 実行は `cargo about generate --offline --locked --fail --format json`。ネットワーク(clearlydefined.io)を使わないので、どの環境でも同じ結果になる。
- `cargo metadata` は全ターゲットのクレートを要求する。環境変数 `CARGO_NET_OFFLINE` が `true` でなければ、生成の前に `cargo fetch --locked` を実行する。`true` の場合(AUR の `build()`)は、先に取得されている前提にする。
- 設定は `src-tauri/about.toml`。
  - `no-clearly-defined = true`、ビルド依存と開発依存は除く。
  - 許可するライセンスを列挙する。列挙にないものが入ったら、ビルドは失敗する。
  - `libdbus-sys` の clarification を足す(`Apache-2.0 OR MIT`、`LICENSE-APACHE` / `LICENSE-MIT` を SHA-256 つきで指定)。指定がないと、同梱の `vendor/dbus` のライセンス文を非推奨の識別子 `GPL-2.0` と読み取って、検査が失敗する。`vendored` feature は無効で、このソースはコンパイルされない(システムの libdbus を使う)。
- `src-tauri/plugins/tauri-plugin-haptics/Cargo.toml` に `license = "MIT"` を足す(ないと `--fail` で失敗する)。
- 中間の出力は、`.gitignore` に入れたディレクトリに置く。

`cargo-about` は、出荷するクレートの一覧と、ライセンスの検査(`--fail`)だけに使う。本文は、各クレートの `manifest_path` のディレクトリから、上の規則で読む(`cargo-about` の本文は、ファイルを拾えないと権利者名が空欄の標準の文面になるため使わない)。出力には、クレートごとに名前、バージョン、`authors`、`repository`、`license` の式、本文を含める。MPL-2.0 のクレートのソースへのリンクは、そのクレート自身の名前とバージョンから作る(`cargo-about` の `source_path` は、同じ本文をまとめるので、別のクレートを指すことがある)。

### 2. npm の通知(Vite の `build.license`)

- 収集は、Vite 標準の `build.license` を使う(インストール済みの 7.3.8 で確認)。出力チャンクのモジュール ID から `node_modules` のパッケージを集め、名前、バージョン、`license` の識別子、ライセンスファイルの本文を出力する。`fileName` を `.json` にすると JSON になる。自作の収集は作らない。
- `pnpm licenses --prod` は使わない(`svelte` のような開発用の依存が、成果物に入るため)。
- 標準の機能にない次の処理を、小さな Vite プラグインにする。
  - 識別子がないパッケージがあれば、ビルドを失敗させる。本文は、上の「本文の規則」で読む(Vite が選ぶ 1 ファイルは使わない)。
  - 識別子が、許可する一覧(完全一致の文字列で持つ。`MIT OR Apache-2.0` のような式もそのまま列挙する)になければ、ビルドを失敗させる。
  - Rust の中間出力、手書きの補足、Android の一覧との結合。
- 標準の機能は、チャンク以外のアセットと、CSS の `@import` だけで取り込むパッケージ(`tailwindcss`、`tw-animate-css` など)を見ない可能性がある。実装で出力を確認し、出なければ手書きの補足に入れる。
- `public/` のファイルは、そのまま `dist` にコピーされ、モジュール ID に出ない。手書きの補足だけで扱う。
- 収集のための依存は足さない(`NOTICE` を読むための `tm-grammars` / `tm-themes` は除く。下記)。

### 3. Android の依存(Gradle プラグイン)

- 直接の依存と推移的な依存(release の実行時クラスパス)を、Gradle プラグインで集める。手書きの一覧は作らない。
- 出力の一覧は**コミットする**。フロントのビルド(通知の JSON を作る)と Rust のコンパイル(JSON を埋め込む)は Gradle より先に走るので、ビルド中の Gradle の出力は、同じビルドの通知に間に合わないため。
  - Dependabot は Gradle を対象にしていないが、cargo の更新で一覧が変わることはある。`tauri-android` と各プラグインの Android プロジェクトはクレートに含まれるので、`tauri` やプラグインを上げると、Gradle の依存が増減しうる。`rustls-platform-verifier` のバージョンも `Cargo.lock` に追従する。一覧にバージョンを含めないことで、差分が出る場面は部品の増減に限られる。差分が出たら、その PR は一覧を作り直すまで CI が失敗する。
  - `test.yml` の `android-build` ジョブが一覧を作り直し、コミットされたものと違えば失敗する。
- 成果物に付属する `NOTICE`(jar の直下か `META-INF/`)は、Gradle のタスクで集め、一覧の各項目に本文として入れる。AAR の中のクラスの jar 以外にある `NOTICE` は見ない。
- この種のプラグインは、ライセンスの名前や URL は出しても、本文は出さないことがある。その場合は、ライセンスの識別子ごとの本文(Apache-2.0 など)を `licenses/` に置いて結び付ける。本文を用意していない識別子があれば、結合の段階でビルドを失敗させる。
- プラグインは、実装の最初に次の条件で選ぶ。候補は `cashapp/licensee` と `jaredsburrows/gradle-license-plugin`。
  - Android Gradle Plugin 8.11.0 / Gradle 8.14.3 で動く。
  - release の推移的な依存とライセンスを、機械で読める形で出力できる。
  - アプリの実行時の依存を増やさない(このため、Google の oss-licenses プラグインは使わない)。
  - どちらも満たさなければ、実装を止めて相談する。

### 4. 手書きの補足

`licenses/` 配下に、本文と一覧を置く。

| 対象 | 内容 |
|---|---|
| tsumugi | ルートの `LICENSE`(コピーを持たず、ビルド時に読む) |
| `@misskey-dev/emoji-assets` のパッケージ自体 | MIT(`LICENSE-CODE`、Misskey Project)。画像は `public/` にコピーされるので、モジュール ID には出ない |
| Twemoji の画像 | CC-BY 4.0 の帰属表示と本文 |
| Fluent Emoji の画像 | MIT |
| `llama.cpp` が取り込んでいる部品 | `llama.cpp` 本体の `LICENSE` はクレートの直下にないので、これも手で載せる。`common` feature でコンパイルされる `vendor/` の部品(cpp-httplib、nlohmann/json、subprocess.h、xxHash、rotate-bits、SHA-1 / SHA-256。ビルド出力で確認)を足す |
| SQLite(`libsqlite3-sys` が同梱) | パブリックドメインである旨 |
| Rust の標準ライブラリ | MIT / Apache-2.0 と、Unicode のデータ。`cargo metadata` に出ないので手で載せる |
| WebView2 ローダー(Windows。`webview2-com-sys` が同梱するバイナリを静的にリンク) | `Microsoft.Web.WebView2` の `LICENSE.txt`(BSD-3-Clause) |
| Shiki の文法とテーマ | `@shikijs/langs` と `@shikijs/themes` には、パッケージの `LICENSE` しかない。`tm-grammars` / `tm-themes`(開発用の依存。バージョンは `@shikijs/*` に合わせ、ずれたらビルドを失敗させる)の `NOTICE` から、**バンドルに入った分だけ**を取り出す。`MIT`、`Apache-2.0`、`BSD`、`ISC` 以外が入るか、表示がなければ、ビルドを失敗させる。`NOTICE` にない `yaml` と `toml` は、出どころの TextMate バンドルの表示を `shikiNoticeOverrides` で指定する |
| `libc++_shared.so`(NDK から APK にコピー) | Apache-2.0 with LLVM exception |

通知音の WAV(`src-tauri/assets/sounds/`)は、このプロジェクトで合成したものなので、載せない。

**テンプレートの残りを消す。** `frontend/public/icons.svg` はどこからも参照されておらず、外部サービスのロゴ(Bluesky など)を含む。`favicon.svg` は `index.html` が参照するだけで、同じコミット(Phase 1)で追加されている。どちらも Vite のテンプレート由来とみられるので、`index.html` の `<link rel="icon">` と一緒に削除し、通知の対象にしない。

**Shiki は、使う文法とテーマだけを読み込む。** `shiki`(全部入り)を読み込むと、使わない文法とテーマまで成果物に入り、その中に GPL のもの(`ada`、`gnuplot`、`nginx`、`org`、`racket`、`ahk2` の文法と `aurora-x` のテーマ)があった。`lib/shiki.ts` は `shiki/core` と個別の読み込みを使う(`@shikijs/langs` と `@shikijs/themes` を直接の依存にする)。対応する言語とテーマは変えない。

### 5. 出力と表示

- Vite プラグインが、Rust の中間出力、npm の一覧(`build.license` の出力)、手書きの補足、Android の一覧をまとめて、`dist/third-party-licenses.json` を 1 つ出力する。Android の分は、Rust と同じく全配布物に入る。同じ本文は 1 回だけ持ち、部品の側から参照する。
- npm の収集と検査は、すべての `vite build` で行う(PR の CI でも失敗に気づける)。`dist/third-party-licenses.json` を出力するのは、Rust の中間出力があるときだけ。古い中間出力が混ざらないように、リリースビルドの生成は毎回作り直し、デバッグビルドは中間出力を消す。`tauri` を経由しない手元の `pnpm build` には、以前の中間出力が残っていれば使われる(配布には使わない経路なので許容する)。
- メインの JS には含めない。About の「オープンソースライセンス」ボタンを押したときに読み込む。大きさは、`cargo-about` の本文が約 380KiB(全ターゲット、631 クレート、250 種類)。出力は、全体で約 1.4MiB。`cargo-about` の JSON はそのままだと約 6.5MB あるので、必要な項目だけに絞る。
- 画面は、本文を選んだ分だけ描画する(大きい `NOTICE` を一覧と一緒に描画しない)。
- 画面は、部品の一覧と、選んだ部品のライセンス本文を表示する。外部リンクは、About の画面と同じく `openUrl` を呼ぶボタンで開く。
- アカウントを追加する前の画面(アカウントの追加)からも開ける。設定(About)は、アカウントがないと開けないため。
- 通知がない場合(`cargo tauri dev`、`pnpm build` だけのビルド、デバッグビルド)は、「リリースビルドで生成されます」と表示する。npm の分だけがある状態を、完全な通知のように見せない。

## 失敗の扱い

| 状況 | 結果 |
|---|---|
| リリースビルド(`TAURI_ENV_DEBUG` が `true` でない)で `cargo-about` がない | ビルドを失敗させ、インストール方法を表示する |
| 許可していないライセンス、読み取れないライセンス | ビルドを失敗させる |
| デバッグビルド(`TAURI_ENV_DEBUG=true`) | Rust の通知の生成を省き、警告を出す |
| `tauri` を経由しない `pnpm build`、`cargo build` | 生成しない(`cargo-about` は不要) |
| 画面で通知の読み込みに失敗した | 画面内にエラーを表示する |

黙って通知なしの配布物ができないことを優先する。

## ビルド環境の変更

- **AUR**(`tsumugi`、`tsumugi-git`): `makedepends` に `cargo-about` を足す。`prepare()` の `cargo fetch` から `--target` を外す。手元の計測では、`CARGO_HOME` が約 1.1GiB から約 1.9GiB に増える。
  - `tsumugi` が取得する v0.13.1 のソースには、この仕組みがない。次のリリースから有効になる。
- **`release.yml` / `nightly.yml`:** デスクトップと Android のジョブで `cargo-about` を入れる。
- **`test.yml`:** `cargo-about` の生成だけを行うジョブを足し、許可していないライセンスの追加を PR で検出する。`android-build` はデバッグビルドなので `cargo-about` は入れず、Android の依存の一覧の確認だけを足す。
- `cargo-about` のバージョンは固定し、Arch の `extra` にある 0.8.4 で動く設定にする。CI では、固定版のビルド済みバイナリを使えるか確認する(`taiki-e/install-action`)。
- 手元でリリースビルドをする人向けの手順を、README と `CLAUDE.md` に書く。

## テスト

- Vite プラグインの単体テスト: 結合、本文の重複排除、ライセンス不明と許可していない識別子で失敗すること。収集そのものは Vite の機能なので、テストしない。
- 画面の単体テスト: 一覧の表示、本文の表示、通知がない場合の表示、読み込みの失敗。
- Android の依存の検査: CI が一覧を作り直して、コミットされたものと比べる。
- 手動の確認:
  - リリースビルドで、CSP が有効な状態で画面が表示される。
  - 出力に、tsumugi の `LICENSE`、`svelte`、`symphonia`(ソースへのリンクつき)、Twemoji の帰属表示がある。
  - ネットワークを切った状態で生成できる。
  - クリーンな Arch のコンテナで `tsumugi-git` がビルドできる。

## 既知の制限

- Rust の標準ライブラリが依存する外部クレートの著作権表示は、載せていない(Rust の公式の一覧は約 1.5MB)。
- パッケージのファイルは、直下(と `LICENSES/`)だけを見る。取り込まれたソースの中にある表示は、手書きの補足で扱う(2026-12-05 に下位ディレクトリを調べ、コンパイルされる `ring` の 2 件、`regex-syntax` の Unicode の表、`wayland-protocols` を足した)。依存の更新で増えても、自動では気づけない。
- 差し替えは、取得した時点の本文を持つ。依存の側でライセンスや著作権者が変わっても、気づけない。
- Android の AAR で、クラスの jar の外にある `NOTICE` は拾わない。
- Android の一覧はコミットするので、依存を変えたときは作り直しが要る(忘れると CI が失敗する)。
- 全ターゲットをまとめるので、ある配布物に入っていないクレートも一覧に載る。
- `cargo-about`、Vite、Gradle プラグインは、依存の解決結果から集める。依存の中に取り込まれた別の部品は、拾えないことがある。

## 事前に確認したこと(2026-12-04、`cargo-about` 0.8.4)

- このマシン向けのクレートだけを取得した状態では、`--frozen` の生成が失敗する。全ターゲットを取得すれば、ネットワークを切っても成功する。
- 全 9 ターゲットをまとめた `--frozen --fail` の生成は、次の 3 つを入れた一時コピーで、ネットワークを切って成功した: `libdbus-sys` と `ring` の clarification、`tauri-plugin-haptics` の `license`。`ring` の 2 つのファイルが、本文のまま出力に入ることも確認した。(のちに、本文はパッケージのファイルから読むことにしたので、`ring` の clarification は使わない。)
- 許可するライセンスは、この確認では次を指定した: MIT、Apache-2.0、Apache-2.0 WITH LLVM-exception、BSD-2-Clause、BSD-3-Clause、ISC、MPL-2.0、Zlib、Unicode-3.0、Unicode-DFS-2016、CC0-1.0、0BSD、BSL-1.0、Unlicense、MIT-0、OpenSSL、CDLA-Permissive-2.0。実装では、実際に使われるものに絞る。
- `tm-grammars` 1.32.22 と `tm-themes` 1.12.12 のパッケージに `NOTICE` がある。
- `TAURI_ENV_DEBUG` は、`tauri-cli` 2.11.4 にある。値の渡り方は実装で確認する。
