# Android で DB キャッシュの検証系 TLS モードに OS の CA を使えるようにする(Issue #741)

## 目的

#540 で、Postgres / MySQL キャッシュ DB の TLS モード(`VerifyCa` / `VerifyFull`)を選べるようにした。デスクトップは OS のストアの CA を信頼するが、Android は sqlx が OS の CA を読めないため、検証系のモードで **CA 証明書(PEM)の入力が必須**になっている。HomeLab の私的 CA をユーザー CA として端末に入れていても、DB 接続だけは使えない(REST / WebSocket は #539 で通る)。

Android でも、検証系のモードで OS の CA(システム CA とユーザー CA)を信頼できるようにし、PEM は「OS の CA に加えて信頼する」任意入力に戻す。

成功の条件:

- Android で、ユーザー CA(設定画面から入れた CA)に私的 CA を入れた端末で、PEM を入力しなくても、`VerifyCa` / `VerifyFull` で私的 CA の DB に接続できる。
- Android で、システム CA(公開 CA)のサーバーにも、PEM なしで検証系のモードで接続できる。
- PEM を入力した場合は、OS の CA に加えて信頼される(デスクトップと同じ意味)。
- OS の CA を取り出せなかった場合も、検証を省かない。平文にも検証なしにも落ちない(従来と同じく、検証が失敗して接続しない)。
- デスクトップの挙動は変わらない。

含まないもの:

- REST / WebSocket / WebView の CA の扱い(#539 で OS に任せている)。
- `sqlx` 以外の経路、クライアント証明書。

## 現状

- sqlx の TLS ルートは `rustls-native-certs` で、`openssl-probe` が CA の場所を探す。Android の探索先は Termux のパスだけで、アプリの端末の CA は 0 件になる(#540 の実測: エミュレーター API 34 で `load_native_certs()` が 0 件)。
- `/system/etc/security/cacerts` と `/apex/com.android.conscrypt/cacerts` には 134 件あり、アプリの uid からも読めるが、探索先に入っていない。`SSL_CERT_DIR` で指すと 134 件読める。
- **訂正**: #540 の spec と Issue #741 は、ユーザー CA の置き場所 `/data/misc/user/0` が「アプリの uid から `Permission denied`」と書いた。これは `run-as`(アプリの uid を借りるが、補助グループが落ちる)で測った結果だった。実際のアプリのプロセスは、グループ `9997`(`everybody`)を持ち(`/proc/<pid>/status` の `Groups: 3003 9997 20192 50192`)、`/data/misc/user/0` は `drwxr-x--- system everybody` なので、実プロセスからは読める可能性が高い(SELinux を含めて直接は未確認)。ただし、下の方式は、ファイルを直接読まず、OS の API で取り出すので、この点には依存しない。
- `DbTls::validated(android: bool)` が、Android の検証系のモードで `ca_pem` が無ければ `Error::Invalid` にする。UI(`CacheBackendSettings.svelte`)も、スマホで同じ条件のとき保存を止め、ヒント(`db-tls-android-hint`)を出す。
- Rust の JNI は、`tls.rs` の `init_android()` が `ndk_context`(tao が初期化済みの JavaVM と Application コンテキスト)と `jni` 0.22 で、すでに使っている。

## 方式の選択

| 案 | 内容 | 評価 |
|---|---|---|
| A. `SSL_CERT_DIR` | 起動時に、システム CA のディレクトリ(とユーザー CA のディレクトリ)を `SSL_CERT_DIR` に設定する | 最小。ただしファイルの配置(ユーザー ID を含む)と SELinux に依存し、ユーザーが無効にしたシステム CA を無視する。環境変数はプロセス全体に効く |
| B. Kotlin から渡す | `MainActivity.kt` で `AndroidCAStore` を PEM にして JNI で Rust に渡す | 動くが、Kotlin の変更と、受け口と、起動順序(最初の DB 接続が先に走る)の問題が増える |
| **C. Rust から JNI で `KeyStore` を呼ぶ(採用)** | `java.security.KeyStore.getInstance("AndroidCAStore")` を、Rust の JNI から直接呼ぶ | OS の公式 API で、システム CA・ユーザー CA・無効にした CA の扱いを OS に任せられる。Kotlin の変更が無く、接続のたびに呼べるので順序の問題が無い |

C を採用する。`KeyStore` は Java の標準ライブラリ(ブートクラスローダー)なので、ネイティブスレッドからでも `find_class` で見つかる(アプリ自身のクラスを探すときの ClassLoader の問題が無い)。

## 設計

### 取り出す(`src-tauri/src/os_ca.rs`、新規)

```rust
/// Android の OS の CA(システム CA とユーザー CA)を PEM にして返す。Android 以外は `None`。
pub(crate) fn os_ca_pem() -> Option<String>

/// OS の CA と、設定の CA(PEM)を連結する。どちらも無ければ `None`。純粋な関数。
pub(crate) fn merge_root_pems(os: Option<String>, user: Option<&str>) -> Option<String>

/// sqlx に渡すルート(PEM)。検証系のモードのときだけ、OS の CA + 設定の CA。
/// `async`: Android の JNI を `spawn_blocking` に入れるため。
pub(crate) async fn root_pem_for_connect(tls: &DbTls) -> Option<String>
```

- `os_ca_pem()` の Android 実装は、`tls.rs` の `init_android()` と同じやり方(`ndk_context` から JavaVM を作り、`attach_current_thread`)で、次を呼ぶ。
  1. `KeyStore.getInstance("AndroidCAStore")` → `load(null)`
  2. `aliases()`(`Enumeration<String>`)を `hasMoreElements` / `nextElement` で回す
  3. 各 alias で `getCertificate(alias)` → `getEncoded()`(DER の `byte[]`)
  4. rustls が使えない DER を除く(`keep_usable_roots`)。sqlx は、渡された PEM の証明書を 1 件でも `RootCertStore` に足せないと接続全体を失敗させる(デスクトップの OS のルートは、読めないものを警告で飛ばす)ので、OEM や古いユーザー CA の変則的な証明書で、正しい設定の接続まで失敗しないよう、渡す前に sqlx と同じ `RootCertStore::add` で足せるものだけを残す
  5. DER を PEM に直す(`domain::db_tls` の `der_to_pem`。DER のスライスを受ける `pub(crate)`)
- ローカル参照は、alias ごとに `with_local_frame` で解放する(JNI の既定のローカル参照の上限は 512 で、alias が 130 件以上あり、1 件で複数の参照を作るため)。Java の例外は、そのたびに確認して `exception_clear` する。alias 1 件の失敗は、その alias だけを飛ばして続ける(全部を捨てない)。飛ばした件数と、`MAX_ALIASES`(4096)で打ち切ったことは、`log::warn!` に出す。JNI 全体が失敗したときだけ `Err` にして、次の項の `None` になる。
- 失敗(JNI の初期化前、例外、alias が 0 件など)したときは、`log::warn!` を出して `None` を返す。**検証は省かない**: ルートは設定の CA(PEM)だけになり、足りなければ従来どおり `UnknownIssuer` などで接続が失敗する(`TLS error:` の見出しになる)。
- 取り出しは、`connect()` のたびに 1 回(プールを作るとき)。ユーザーが後から CA を入れた場合は、次の `connect()` から効く。CA は 130〜150 件(PEM で 200KB 弱)で、sqlx は接続のたびに `ssl_root_cert_from_pem` の PEM を読み直すが、数 ms で済む。
- `connect()` は `async` なので、JNI の呼び出しは `tokio::task::spawn_blocking` に入れる。

### つなぐ(両バックエンド)

`PostgresBackend::connect` / `MySqlBackend::connect` の `params.tls.ca_pem_for_connect()` を、`root_pem_for_connect(&params.tls).await` に置き換える(`DbTls::ca_pem_for_connect` は使われなくなるので削除する)。`Prefer` / `Require` は証明書を検証しないので、今までどおり何も渡さない(OS の CA も取り出さない)。デスクトップでは `os_ca_pem()` が `None` なので、渡す PEM は従来と同じ(設定の CA だけ)。

### 「Android で PEM 必須」をやめる

- `DbTls::validated(android: bool)` から `android` を外す(`validated(self)`)。`with_validated_tls(android)` と、`commands/cache_backend.rs` の `cfg!(target_os = "android")` も外す。PEM の検証(証明書として読める、秘密鍵や証明書以外は残さない)は、そのまま。
- UI から、スマホ用の保存の停止(`needsCa` / `missingCa`)、ヒント(`db-tls-android-hint`)、`isMobilePlatform` の import を外す。PEM 欄の説明「OS のストアにある CA に加えて信頼します。私的 CA を OS に入れていない場合に使います。」は、Android にもそのまま当てはまる。
- 古い設定は影響を受けない(保存形式は変わらない)。

### ドキュメント

- `docs/guide/user-guide.md`: 「Androidでは、DBへの接続でOSのCAを使えないため、検証するモードではCA証明書(PEM)の入力が必須です」を、「AndroidでもOSのCA(システムCAとユーザーCA)を信頼します」に直す。
- `CLAUDE.md` の `tls.rs` の段落: 「Android は `rustls-native-certs` が OS のストアを探せない(…ユーザー CA はアプリが直接読めない)ので、検証系のモードは `ca_pem` が必須」を、「Android は `rustls-native-certs` が OS のストアを探せないので、`os_ca.rs` が JNI で `AndroidCAStore`(システム CA + ユーザー CA)を取り出して足す」に直す。ユーザー CA が「直接読めない」という記述は、実測の誤りだったので消す。
- `docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md` の Android の節に、この Issue で解消した旨と、ユーザー CA の記述の訂正への参照を足す。
- Issue #741 に、ユーザー CA の実測の訂正をコメントする。

## テスト

- **単体**(Rust、デスクトップで走る):
  - `merge_root_pems`: 両方なし → `None`、片方だけ、両方(連結して、証明書が全部読める)、空白だけの設定の CA。
  - `root_pem_for_connect`: `Prefer` / `Require` は `None`(設定の CA があっても)、検証系は設定の CA を返す(デスクトップでは OS の CA が無いので、設定の CA だけ)。
  - `der_to_pem`(DER → PEM): `rcgen` の証明書で、PEM に直して読み直した DER が元と同じ。複数件。`Vec<u8>` も受け取れる。
  - `keep_usable_roots`: rustls が使えない DER(壊れたバイト列、空)を除き、使えるものだけを順序どおり残す。
  - `DbTls::validated(self)`: Android の PEM 必須の期待を外し、検証系のモードで PEM なしが通る。
- **フロント**(Vitest): スマホ(`isMobilePlatform` が真)でも、検証系のモードで PEM が空のまま保存できる。ヒントが出ない。
- **Android のビルド**: `cargo check --lib --target aarch64-linux-android --no-default-features --features custom-protocol`(JNI のコードは `cfg(target_os = "android")` の中なので、これで型が確かめられる)。CI の `android-build` ジョブも見る。
- **Android エミュレーター**(API 34、x86_64、`-read-only` の AVD)。私的 CA の TLS Postgres(SAN `10.0.2.2`)に、PEM なしで繋ぐ:
  1. CA を入れる前: `VerifyFull` + PEM なしは、`TLS error: … UnknownIssuer` で失敗する(OS の CA を取り出しても、私的 CA は無い)。
  2. ユーザー CA に入れた後(`adb root` で `/data/misc/user/0/cacerts-added/<subject_hash_old>.0` に置く。ロック画面と設定画面の操作を省くため): 同じ設定で成功する(サーバー側 `ssl=t`)。
  3. PEM を入力した場合も、引き続き成功する。
  4. 公開 CA のサーバーは、DB に用意できないので、`os_ca_pem()` が返す件数(システム CA を含む 130 件前後)を、一時的なログで確かめる(コミットしない)。
  - 実機スマホは対象にしない(`adb -s emulator-5570` だけを使う)。ビルドとエミュレーターは同時に動かさない(OOM の前例)。

## 計画の最初に確認すること

- `jni` 0.22.4 で、`find_class` / `call_static_method` / `call_method` / `with_local_frame` / 配列の変換が、この用途でどう書けるか(`tls.rs` の `init_android()` の書き方に合わせる)。`cargo check --target …-android` で確かめる。
- `AndroidCAStore` の `aliases()` が、ユーザー CA(`user:` で始まる alias)を、アプリのプロセスから返すこと(エミュレーターで確認)。`adb root` で置いたファイルを、実際のユーザー CA の追加と同じように読むこと。
- `attach_current_thread` を tokio のワーカー(`spawn_blocking`)から呼べること。
- `der_to_pem` を DER の `&[impl AsRef<[u8]>]` を受ける形にしても、`validate_ca_pem` の既存のテストが通ること。
