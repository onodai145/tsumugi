# パッケージにライセンスファイルがない依存の差し替え

`licenses/supplement.json` の `rustTextOverrides`(キーはリポジトリの URL)と `npmTextOverrides`(キーはパッケージ名)から参照する。パッケージにファイルがあるときは使わない。

新しく足すときは、クレートの `Cargo.toml` の `license` と本文の種類が一致することを確かめる(リポジトリ直下のファイルが、宣言と食い違うことがある)。公開時のコミットは、クレートの `.cargo_vcs_info.json` にある。

| ファイル | 取得元(コミット) |
|---|---|
| `bytecodealliance-wasm-tools-LICENSE-APACHE.txt` | https://github.com/bytecodealliance/wasm-tools (`e66235859a6e`) の直下(wasmparser。クレートにファイルが無い) |
| `bytecodealliance-wasm-tools-LICENSE-Apache-2.0_WITH_LLVM-exception.txt` | https://github.com/bytecodealliance/wasm-tools (`e66235859a6e`) の直下 |
| `bytecodealliance-wasm-tools-LICENSE-MIT.txt` | https://github.com/bytecodealliance/wasm-tools (`e66235859a6e`) の直下(著作権者の行は、上流のファイルに無い) |
| `DoumanAsh-clipboard-win-LICENSE.txt` | https://github.com/DoumanAsh/clipboard-win (`3b27cf2bfd1a`) の直下 |
| `OpenByteDev-dlopen2-LICENSE.txt` | https://github.com/OpenByteDev/dlopen2 (`cc80e4a0a90d`) の直下 |
| `SeaQL-sea-query-LICENSE-APACHE.txt` | https://github.com/SeaQL/sea-query (`f4f75ea470ce`) の直下 |
| `SeaQL-sea-query-LICENSE-MIT.txt` | https://github.com/SeaQL/sea-query (`f4f75ea470ce`) の直下 |
| `dropbox-rust-alloc-no-stdlib-LICENSE.txt` | https://github.com/dropbox/rust-alloc-no-stdlib (`0a81fd6928ea`) の直下 |
| `h4llow3En-mac-notification-sys-LICENSE-Apache.txt` | https://github.com/h4llow3En/mac-notification-sys (`deb559683962`) の直下 |
| `h4llow3En-mac-notification-sys-LICENSE-MIT.txt` | https://github.com/h4llow3En/mac-notification-sys (`deb559683962`) の直下 |
| `jni-rs-jni-rs-LICENSE-APACHE.txt` | https://github.com/jni-rs/jni-rs (`5ae9458a4ec4`) の直下 |
| `jni-rs-jni-rs-LICENSE-MIT.txt` | https://github.com/jni-rs/jni-rs (`5ae9458a4ec4`) の直下 |
| `jni-rs-jni-sys-LICENSE-APACHE.txt` | https://github.com/jni-rs/jni-sys (`64d77b7a5f11`) の直下 |
| `jni-rs-jni-sys-LICENSE-MIT.txt` | https://github.com/jni-rs/jni-sys (`64d77b7a5f11`) の直下 |
| `madsmtm-objc2-LICENSE.md` | https://github.com/madsmtm/objc2 (`b4167b582b2f`) の直下 |
| `pdeljanov-Symphonia-LICENSE.txt` | https://github.com/pdeljanov/Symphonia (`6d533f261509`) の直下 |
| `rust-mobile-ndk-LICENSE-APACHE.txt` | https://github.com/rust-mobile/ndk (`49bbbba16c58`) の直下 |
| `rust-mobile-ndk-LICENSE-MIT.txt` | https://github.com/rust-mobile/ndk (`49bbbba16c58`) の直下 |
| `rust-windowing-android-ndk-rs-LICENSE-APACHE.txt` | https://github.com/rust-windowing/android-ndk-rs (`10f2ba388fca`) の直下 |
| `rust-windowing-android-ndk-rs-LICENSE-MIT.txt` | https://github.com/rust-windowing/android-ndk-rs (`10f2ba388fca`) の直下 |
| `rustaudio-sample-LICENSE-APACHE.txt` | https://github.com/rustaudio/sample (`97c3bb9b2363`) の直下 |
| `rustaudio-sample-LICENSE-MIT.txt` | https://github.com/rustaudio/sample (`97c3bb9b2363`) の直下 |
| `rustls-rustls-platform-verifier-LICENSE-APACHE.txt` | https://github.com/rustls/rustls-platform-verifier (`252e25161a91`) の直下 |
| `rustls-rustls-platform-verifier-LICENSE-MIT.txt` | https://github.com/rustls/rustls-platform-verifier (`252e25161a91`) の直下 |
| `specta-rs-specta-LICENSE.txt` | https://github.com/specta-rs/specta (`e7fd23f586b9`) の直下 |
| `specta-rs-tauri-specta-LICENSE.txt` | https://github.com/specta-rs/tauri-specta (`e5e578fb339f`) の直下 |
| `utilityai-llama-cpp-rs-LICENSE-APACHE.txt` | https://github.com/utilityai/llama-cpp-rs (`955aa2f72463`) の直下 |
| `utilityai-llama-cpp-rs-LICENSE-MIT.txt` | https://github.com/utilityai/llama-cpp-rs (`955aa2f72463`) の直下 |
| `whatisinternet-inflector-LICENSE.md` | https://github.com/whatisinternet/inflector (`a4a95eac7504`) の直下 |
| `wravery-webview2-rs-LICENSE.txt` | https://github.com/wravery/webview2-rs (`dffa41a8a46d`) の直下 |
| `tauri-apps-plugins-workspace-LICENSE_MIT.txt` | https://github.com/tauri-apps/plugins-workspace (`07cc14f742fc`) の直下。npm の `@tauri-apps/plugin-*` は `LICENSE.spdx`(メタ情報)しか配布していない |
| `MPL-2.0.txt` | https://www.mozilla.org/media/MPL/2.0/index.txt(`servo/stylo` は直下にファイルがない) |
| `MIT-without-holder.txt` | MIT の許諾文から、著作権者の行を除いたもの |
| `DelSkayn-rquickjs-LICENSE.txt` | https://github.com/DelSkayn/rquickjs (`65683b3eb73a`) の直下。プラグインのゲスト(`src-tauri/plugin-guest`)に入るので、`rustTextOverrides` ではなく `components` から参照する |
| `wasmi-labs-wasmi-LICENSE-APACHE.txt` | https://github.com/wasmi-labs/wasmi (`73043945031c`) の直下(wasmi / wasmi_core / wasmi_ir / wasmi_collections。クレートにファイルが無い) |
| `wasmi-labs-wasmi-LICENSE-MIT.txt` | https://github.com/wasmi-labs/wasmi (`73043945031c`) の直下 |

`MIT-without-holder.txt` を使うもの(上流に、そのクレートの著作権者の行を持つ本文がない。クレートに `authors` があれば画面に併記される(`objc2` の多くのクレートにはない)):

- `madsmtm/objc2`: リポジトリの `LICENSE.md` は説明だけで、本文を配布していない。
- `jhheider/pdcst`(`wsola`): 公開されたクレートの `Cargo.toml` と README は MIT なので、MIT として扱う。リポジトリ直下の `LICENSE` の中身は Apache-2.0 で、ルートの README(「MIT. See LICENSE.」)と食い違うため、使わない(2026-12-05 に確認)。

`rustaudio-sample-LICENSE-APACHE.txt` は、上流のファイルが Apache-2.0 の短い適用文だけで、全文ではない(`dasp_sample` は MIT との選択で、MIT の全文を併せて載せている)。
