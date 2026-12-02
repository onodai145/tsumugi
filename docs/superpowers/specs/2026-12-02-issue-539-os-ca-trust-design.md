# 全 OS で TLS の検証を OS に任せ、私的 CA を信頼できるようにする(Issue #539)

## 目的

HomeLab の私的 CA / 自己署名のサーバーに、Android からも接続できるようにする。そのために、REST と WebSocket の TLS 検証を、全 OS で OS の検証器(`rustls-platform-verifier`)に任せる。OS やユーザーが入れた CA を信頼するのは、デスクトップの各 OS と同じ挙動にする。

Issue #539 の元の提案(開発者オプションに、CA(PEM)を追加で信頼する設定を置く)は作らない。Issue の調査結果のとおり、Android で OS の CA が使えれば、アプリ内で CA を足す設定は要らないため。

成功の条件:

- Linux で、OS のストアに入れた私的 CA のサーバーに、REST と WebSocket で接続できる。
- Android で、ユーザー CA(設定画面から入れた CA)に入れた私的 CA のサーバーに、REST と WebSocket で接続できる(これまでは `SSL_CERT_FILE` を渡さないと接続できなかった)。システム CA に入れた私的 CA は、サーバー証明書に OCSP か CRL の情報があるときだけ接続できる(下の「Android の失効確認」)。
- Android で、私的 CA のサーバーの画像(アバター・添付)が WebView に表示される。
- 公開 CA のサーバー(`misskey.io` など)には従来どおり接続できる。

含まないもの:

- アプリ内の CA 追加設定、検証の無効化(`danger_accept_invalid_certs`)。
- `sqlx`(DB キャッシュの TLS)。`webpki-roots` だけを使い、`rustls-platform-verifier` を差し込む口が無い。OS のストアを見ないのは現状どおり。
- 設定のエクスポート・インポート、設定画面の変更(新しい設定は無い)。

## 現状

- `reqwest` 0.12 と `tokio-tungstenite` 0.30 の rustls で検証している。信頼するルートは OS のストア(`rustls-native-certs`)と Mozilla 同梱ルート(`webpki-roots`)の和集合。
- Android では `openssl-probe` が OS のストアを見つけられないため、`webpki-roots` だけが頼り。システム CA に入れた私的 CA も信頼されない(エミュレーターで確認済み、Issue の調査結果)。
- 暗号プロバイダは `ring` だけ(`Cargo.lock` に `aws-lc-*` は無い)。`sqlx` も `ring`。
- `Cargo.lock` に `reqwest` 0.13.4 があるが、tsumugi の依存木には現れない。
- E2E は `SSL_CERT_FILE` で私的 CA を渡している(`e2e/scripts/run-app.sh`)。`rustls-platform-verifier` は Linux で `rustls-native-certs` を使うので、同じ手段で通る。

## 設計

### 方針

- `reqwest` を 0.13 に上げる。0.13 は `Client` を作るときに `rustls_platform_verifier::Verifier` を自分で組み立てるので、reqwest 側の TLS 設定は要らなくなる。
- 暗号プロバイダは `ring` のまま。reqwest は `rustls-no-provider` を使い、`aws-lc-sys`(C のビルド。Android は 4 ABI あり、`llama.cpp` のビルドも重い)を増やさない。
- WebSocket は、`tls.rs` で作る `rustls::ClientConfig`(OS 検証)を渡す。reqwest と WebSocket の検証器は、どちらも `rustls-platform-verifier` で揃う。
- デスクトップでも `webpki-roots` の下限をやめ、OS の検証だけにする。`rustls-platform-verifier` の README が、クライアント側のアプリには OS 検証を既定にするのが最良としているため。

### 変更する単位

| 単位 | 役割 | 依存先 |
|---|---|---|
| `src-tauri/src/tls.rs`(新規) | 暗号プロバイダの導入、WebSocket 用の `ClientConfig`、Android の JNI 初期化 | `rustls`、`rustls-platform-verifier` |
| `api/client.rs`、`net_guard.rs`、`api/drive.rs` ほか | reqwest 0.13 への追従のみ | `reqwest` 0.13 |
| `stream/connection.rs` | `connect_async` を、`tls.rs` の設定を渡す呼び出しに置き換える | `tls.rs` |
| `lib.rs` | 起動順序の呼び出し | `tls.rs` |
| `gen/android/app/build.gradle.kts` | Kotlin コンポーネントの取り込み | 公式 Maven |
| `gen/android/app/build.gradle.kts`(NSC の生成)、マニフェスト | ライブラリの Network Security Config に、ユーザー CA の信頼を足したものをビルド時に作る | AAR |

### 依存

- `reqwest`: 0.13、`default-features = false`、feature は `rustls-no-provider` + `json` + `multipart` + `stream`。`query` / `form` / `charset` / `http2` / `system-proxy` など、0.13 で既定または別の feature に分かれたもののうち、いま使っているものは計画で洗い出して足す(現状の 0.12 の既定を引き継ぐ。`system-proxy` はシステムプロキシの尊重のために必要で、`net_guard` が前提にしている)。
- `tokio-tungstenite`: `rustls-tls-native-roots` と `rustls-tls-webpki-roots` を外し、TLS の接続機構だけが残る feature にする(最小の feature は計画で確認する)。
- `rustls`: `ring` プロバイダを明示。`rustls-platform-verifier`: 追加。
- `Cargo.toml` の `openssl-probe` / `webpki-roots` の説明コメントは、この変更で意味が変わるので書き換える。

### 暗号プロバイダと起動順序

この順を守らないとパニックする。

1. `run()` の先頭: `tls::install_crypto_provider()`(`rustls::crypto::ring::default_provider().install_default()`)。すでに導入済みの `Err` は無視する(テストで 2 回呼んでも落ちない)。
2. `setup` の中、`AppState::new` の前: Android のみ `tls::init_android()`。`ndk_context` から JavaVM と Context を取り、`rustls_platform_verifier::android::init_with_env` に渡す。`ndk_context` はここで初期化しない(tao が初期化済み。二重初期化は `assert!` でアプリが落ちる。CLAUDE.md の注意)。失敗したらログに残して続行する。以後、WebSocket は `ws_connector()` が `Err` を返して接続エラー(再接続のバックオフ)になるが、reqwest の https は、上流の検証器が最初のハンドシェイクで「初期化済み」を `expect` で確かめるので panic する(`Err` にできない。実装レビューで判明)。
3. `AppState::new`: reqwest の `Client` を作る(ここで OS 検証器ができる)。
4. WebSocket の最初の接続: `tls::ws_connector()` が `ClientConfig` を 1 回だけ作り、`OnceLock<Arc<ClientConfig>>` に入れる。

### WebSocket

`tls::ws_connector() -> Result<Connector, TlsError>` を置き、`stream/connection.rs:713` の `connect_async(request)` を `connect_async_tls_with_config(request, None, false, Some(connector))` に置き換える。`ClientConfig` の生成に失敗したとき(Android の初期化漏れなど)はパニックにせず、既存の `ws connect failed` ログに合流させる。結果は `RunOutcome::Disconnected` で、再接続のバックオフに乗る。

### Android

- **Gradle**(`gen/android/app/build.gradle.kts`、git 管理)
  - 公式 Maven リポジトリ(`github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/`)を追加する。
  - バージョンは公式の `ValueSource` で `Cargo.lock`(`../../../Cargo.lock`)の `rustls-platform-verifier-android` から読む。Rust 側と必ず一致する。
  - `implementation("org.rustls:rustls-platform-verifier")` を足す(group は `org.rustls`。公式の README の `rustls:` は誤り。実装で確認した)。Maven リポジトリは `content { includeGroup("org.rustls") }` で、この group だけに使う。
- **Network Security Config**: アプリが `android:networkSecurityConfig` を持つと、AAR が同梱する同名のリソース(`res/xml/network_security_config.xml`)を**上書きする**。AAR のものは、CRL を HTTP で配る CA のホスト(`c.pki.goog` など約 370 件)にだけクリアテキストを許可する設定で、これが無いと、OCSP の URL が無い証明書(Google Trust Services、Let's Encrypt など)の失効確認(CRL の取得)が止められ、検証器が `Revoked` を返して公開 CA のサーバーにも繋がらなくなる(上流 Issue #221。実機相当で確認した)。そこで `build.gradle.kts` が AAR の設定を取り出し、`<base-config>` を次の内容に置き換えたものを、ビルドバリアントごとに生成する(ホストの一覧はライブラリの版に追従する。AAR の形が変わったらビルドが止まる)。
  - `<trust-anchors>` はシステム CA とユーザー CA。ユーザー CA は、REST・WebSocket の OS 検証(`X509TrustManagerExtensions` がアプリの設定に従う)と、WebView が直接読む画像などの両方で、設定が要る。
  - `cleartextTrafficPermitted` は、これまでの `usesCleartextTraffic` と同じ(リリースは `false`、デバッグは開発サーバーのため `true`)。NSC があると `usesCleartextTraffic` は無視されるので、値を再現する。
- **R8**: リリースビルドは `isMinifyEnabled = true`。Kotlin コンポーネントのクラスが削られないか確認し、必要なら keep ルールを足す。

### デスクトップの挙動の変化(承知済み)

- Linux では `Client` を作るたびに OS の CA バンドルを読み(WebSocket 用の設定は初回だけ)、`webpki-roots` の下限が無くなる。CA バンドルが 1 つも読めない環境(最小構成のディストリビューションで AppImage を動かす場合など)では、reqwest 0.13 が `Client` を作る時点で失敗するので、アプリは**起動できなくなる**(接続が通らなくなるだけ、ではない)。起動の先頭で `tls::preflight()` が確かめ、`ca-certificates` を入れるか `SSL_CERT_FILE` / `SSL_CERT_DIR` で指すよう、原因を説明して止まる(実装レビューで判明。理由の分からない `expect` の panic にしないため)。
- Windows / macOS のシステムプロキシは、これまでどおり使わない(環境変数のプロキシだけ)。reqwest の `system-proxy` は入れない(0.12 も `default-features = false` で入れていなかった。入れると、プロキシ越しでホスト名の検査 `net_guard` が効かない範囲が広がる)。
- macOS / Windows は OS の検証 API を使う(失効や不信任の判断も OS に従う)。

### セキュリティ上の注意

- ユーザー CA を信頼することは、利用者が自分で端末に入れた CA を信頼することで、デスクトップの各 OS が OS のストアの CA を信頼するのと同じ。
- 追加は OS 側の操作だけで、アプリには検証を無効にする経路も、CA を追加する経路も作らない。
- Maven リポジトリ(GitHub)からの取得は、ビルドの時だけ。バージョンは `Cargo.lock` で固定される。

## テスト

- **単体**: `install_crypto_provider` を 2 回呼んでも落ちない。`ws_connector()` が Linux で作れる。既存の wiremock テストは平文 HTTP なので影響しない。
- **私的 CA(Linux)**: 既存の E2E(`e2e/`)を私的 CA の検証にする。`run-app.sh` が `SSL_CERT_FILE` で私的 CA を渡し、https の Misskey に REST と WebSocket で接続する。CA を渡さない状態では接続が失敗することも確かめる。(`api` / `net_guard` / `stream` は private モジュールで `tests/` から届かず、`rcgen` が依存木に無いので、別プロセスの結合テストは作らない。)
- **E2E**(`e2e/`): 既存のスイートを実行し、Linux で回帰が無いことを確認する(`SSL_CERT_FILE` の経路)。
- **Android エミュレーター**(API 34、確認済み): (1) CA を入れる前は私的サーバーに `UnknownIssuer` で繋がらない、(2) ユーザー CA に入れると REST・WebSocket(ライブでノートが届く)・WebView の画像が通る、(3) 公開 CA(`misskey.omhnc.net`、Google Trust Services)に従来どおり繋がる、(4) R8 を有効にしたビルドでも (2)(3) が通り、`ClassNotFoundException` や初期化エラーが出ない。リリースの Rust ビルドそのものは、重いため実行せず、デバッグビルドに R8 の設定を一時的に当てて確認した。
- **Android の失効確認(実測した制限)**: Kotlin コンポーネントは、チェーンのルートが `/system/etc/security/cacerts` にあるとき(既知のルート)だけ失効を確認し、ユーザー CA のルートでは確認しない(上流 PR #108)。そのため、**システム CA に入れた私的 CA**(root 化した端末やエミュレーターでの注入)は、サーバー証明書に OCSP の URL も CRL の配布点も無いと、`CertPathValidatorException: Certificate does not specify OCSP responder` を `Revoked` として返し、接続できない。検証器に設定は無く(`Verifier::new` の引数は暗号プロバイダだけ)、アプリ側でも切れない。非 root の端末で入れられるのはユーザー CA なので、通常の利用には影響しない。システム CA で使う場合は、サーバー証明書に CRL か OCSP の情報を入れる。
- **CI**: 既存の `android-build` ジョブが、Gradle の取得も含めてビルドを確認する。

## 計画の最初に確認すること

- `ndk_context` が `setup` の時点で初期化済みか(keyring の Android 実装が前提にしているので、そのはずだが、確かめていない)。
- `rustls-platform-verifier` の JNI 初期化が、`jni` 0.22 の API でどう書けるか(`Cargo.lock` に 0.21.1 と 0.22.4 の両方がある)。
- `tokio-tungstenite` 0.30 の `connect_async_tls_with_config` に必要な feature。
- reqwest 0.13 で、いま使っている API(`dns_resolver`、`read_timeout`、`redirect`、`multipart`、`bytes_stream`、`.query(`)がそのまま使えるか。
- Network Security Config の `src="user"` が、WebView のどの通信に効くか(エミュレーターで確認)。
- Gradle 8.14.3 / Kotlin DSL で、公式の `ValueSource` がそのまま動くか。
