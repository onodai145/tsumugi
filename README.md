# tsumugi

[![test](https://github.com/onodai145/tsumugi/actions/workflows/test.yml/badge.svg)](https://github.com/onodai145/tsumugi/actions/workflows/test.yml)
[![codecov](https://codecov.io/gh/onodai145/tsumugi/branch/main/graph/badge.svg)](https://codecov.io/gh/onodai145/tsumugi)
[![Release](https://img.shields.io/github/v/release/onodai145/tsumugi)](https://github.com/onodai145/tsumugi/releases/latest)
[![License: MIT](https://img.shields.io/github/license/onodai145/tsumugi)](LICENSE)
[![Vibe Coding](https://img.shields.io/badge/100%25-vibe%20coded-ff69b4)](https://github.com/onodai145/tsumugi)
[![Powered by Rust](https://img.shields.io/badge/powered%20by-rust-orange?logo=rust)](https://github.com/onodai145/tsumugi)
[![No AI was harmed](https://img.shields.io/badge/no%20AI-harmed-blue)](https://github.com/onodai145/tsumugi)
[![Bugs: yes](https://img.shields.io/badge/bugs-yes-red)](https://github.com/onodai145/tsumugi)
[![Fueled by energy drinks](https://img.shields.io/badge/fueled%20by-energy%20drinks-39ff14)](https://github.com/onodai145/tsumugi)
[![Works on my machine](https://img.shields.io/badge/works%20on-my%20machine-brightgreen)](https://github.com/onodai145/tsumugi)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen)](https://github.com/onodai145/tsumugi)
[![For Krile refugees](https://img.shields.io/badge/for-Krile%20refugees-9cf)](https://github.com/onodai145/tsumugi)
[![GitHub commit activity](https://img.shields.io/github/commit-activity/m/onodai145/tsumugi)](https://github.com/onodai145/tsumugi/commits/main)
[![GitHub last commit](https://img.shields.io/github/last-commit/onodai145/tsumugi)](https://github.com/onodai145/tsumugi/commits/main)

上級者向けMisskeyクライアント。

使い方は [`docs/guide/user-guide.md`](docs/guide/user-guide.md) を参照。

## 特徴

- 複数のタイムライン・リスト・アンテナ・通知などを横に並べて同時に閲覧できるマルチカラムUI
- 1カラム内に複数タブを持たせ、タブ単位で TQL（Tsumugi Query Language）による柔軟なフィルタを設定可能
- 複数のMisskeyアカウントを同時にログインし、投稿やカラムごとに使い分け可能
- テーマ・フォント・背景画像などの詳細なカスタマイズに対応
- 端末内で動く翻訳(PLaMo 3 Translate、デスクトップ版)。サーバーに翻訳機能がなくても使えます。モデルは同梱せず、設定から初回に取得します(約 573MB)。**Built with PLaMo**
- Krileを使ってた人はなんとなく使えるはず

## ダウンロード

> v0.8.0〜v0.13.1 の配布ファイルは、ライセンス上の問題があったため取り下げました。v0.14.0 以降を使ってください。

<!-- release-download-links:start -->
最新版 v0.14.0（[Releases ページ](https://github.com/onodai145/tsumugi/releases/latest)）

| Windows | macOS | Linux | Android |
|---|---|---|---|
| [msi（標準）](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi_0.14.0_x64_en-US.msi) | [dmg（標準）](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi_0.14.0_universal.dmg) | [deb（Debian/Ubuntu）](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi_0.14.0_amd64.deb) | [universal](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi-v0.14.0-android-universal.apk)（不明な場合はこれ） |
| [exe（NSIS）](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi_0.14.0_x64-setup.exe) | [tar.gz](https://github.com/onodai145/tsumugi/releases/latest/download/tsumugi_universal.app.tar.gz) | [rpm（Fedora/RHEL）](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi-0.14.0-1.x86_64.rpm) | [arm64-v8a](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi-v0.14.0-android-arm64-v8a.apk) |
| [ポータブル（インストール不要）](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi-v0.14.0-portable-windows-x64.exe) | | | [armeabi-v7a](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi-v0.14.0-android-armeabi-v7a.apk) |
| | | | [x86_64](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi-v0.14.0-android-x86_64.apk) |
| | | | [x86](https://github.com/onodai145/tsumugi/releases/download/v0.14.0/tsumugi-v0.14.0-android-x86.apk) |
<!-- release-download-links:end -->

### Obtainium で入れる（Android）

[Obtainium](https://github.com/ImranR98/Obtainium) を使うと、GitHub の Releases から APK を取得して、更新の確認もまとめて行えます。

[<img src="docs/images/badge_obtainium.png" alt="Get it on Obtainium" width="194">](https://apps.obtainium.imranr.dev/redirect?r=obtainium://app/%7B%22id%22%3A%22com.onodai.tsumugi%22%2C%22url%22%3A%22https%3A%2F%2Fgithub.com%2Fonodai145%2Ftsumugi%22%2C%22author%22%3A%22onodai145%22%2C%22name%22%3A%22tsumugi%22%7D)

1. 上のバッジをタップします。Obtainium が入っていないときは、入れるための案内が出ます。バッジが使えないときは、Obtainium の「アプリを追加」に `https://github.com/onodai145/tsumugi` を貼り付けるか、次のリンクを開いてください（「アプリを追加」画面に URL が入った状態で開きます）。
   - [obtainium://add/https://github.com/onodai145/tsumugi](obtainium://add/https://github.com/onodai145/tsumugi)
2. Releases には APK が 5 種類（universal / arm64-v8a / armeabi-v7a / x86 / x86_64）あります。入れる前に、アプリの「APK のフィルタ用の正規表現」に端末の ABI を入れて、1 種類に絞ってください。多くのスマホは `arm64-v8a` です。ABI が分からないときは `universal` にします。
3. 追加すると、最新の APK を取得して入れられます。以降は Obtainium が更新を確認します。

バッジの画像は [Obtainium](https://github.com/ImranR98/Obtainium)（GPL-3.0）のものです。

動作環境:

- Windows 10 以降
- macOS 10.15（Catalina）以降
- Linux: glibc 2.39 以降（Ubuntu 24.04 相当）と `webkit2gtk-4.1`
- Android 8.0（API 26）以降

## 開発者向け情報

以下はソースからビルド・開発する人向けの情報。単に使いたいだけなら [ダウンロード](#ダウンロード) を参照。

Tauri v2 + Rust コア + Svelte フロント。設計は [`docs/design/`](docs/design/) を参照（設計書 / TQL フィルタDSL / ロードマップ）。

### 必要環境

- Rust（stable/nightly）, `cargo`
- Node.js + `pnpm`
- `cargo-tauri` CLI（`cargo install tauri-cli` もしくは同梱）
- リリースビルド（`cargo tauri build`）には `cargo-about` 0.8.4（`cargo install cargo-about --version 0.8.4 --locked`）。配布物に含めるライセンス通知を生成する
- Linux は `webkit2gtk-4.1` / `libsoup-3.0` / `gtk+-3.0` 等の系ライブラリ

### 起動方法

#### 開発（ホットリロード）

```sh
cargo tauri dev
```

これ一発で vite dev サーバ（`127.0.0.1:5173`）とアプリの両方が起動する。

> **Linux/Wayland（Hyprland 等）:** WebKitGTK の DMABUF レンダラが NVIDIA ドライバの
> 未対応バッファ形式を要求し `Gdk Error 71 (protocol error)` で描画が落ちることがある。
> 本アプリは Linux では `__NV_DISABLE_EXPLICIT_SYNC=1` を既定でセットして HW アクセラレー
> ションを維持したまま回避する（`src-tauri/src/main.rs`）。なお効かない場合は
> `WEBKIT_DISABLE_DMABUF_RENDERER=1`（HW アクセラレーションは失われる）や
> `GDK_BACKEND=x11 cargo tauri dev` を試す。

> **注意:** `./target/debug/tsumugi` や `cargo run` を**単体で直接起動しないこと**。
> Tauri の debug ビルドはフロントを dev サーバ（`devUrl` = `127.0.0.1:5173`）から読み込むため、
> vite が動いていないと `Could not connect to 127.0.0.1:5173: Connection refused` になる。
> 開発時は必ず `cargo tauri dev` を使う。

#### スタンドアロン（vite 不要の単体アプリ）

```sh
cargo tauri build
```

release ビルドはフロントを埋め込む（`frontendDist`）ため、生成物は dev サーバ無しで単体起動できる。

### 構成

- `src-tauri/` … Rust コア（api / stream / store / filter / session / commands / domain）
- `frontend/` … Svelte + Vite（ui / render / input）
- Rust→TS 型・コマンド・イベントは `tauri-specta` で `frontend/src/bindings/tauri.gen.ts` に自動生成
  （`cargo test` の `generates_frontend_bindings` でも再生成される）

### テスト

```sh
cd src-tauri && cargo test           # Rust（実 Misskey 疎通テストは #[ignore]）
cd frontend  && pnpm exec svelte-check
```

### バージョニング / リリース

[`docs/design/release-process.md`](docs/design/release-process.md) を参照。

## ライセンス

[MIT License](LICENSE)

翻訳モデル「PLaMo 3 Translate」(Preferred Networks)は本ソフトウェアに同梱していません。ユーザーが設定からダウンロードして使うもので、[PLaMo Community License](https://huggingface.co/pfnet/plamo-3-translate-0.8b-GGUF/blob/1cf96ae02133958a20074bfdfab76517bb737d00/LICENSE/ja) に従います。個人・非商用の利用は無料で、商用で利用する場合は事前の登録などの条件があります。**Built with PLaMo**
