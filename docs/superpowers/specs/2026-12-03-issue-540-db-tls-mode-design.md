# Postgres / MySQL キャッシュ DB の TLS モードを設定で選べるようにする(Issue #540)

## 目的

Postgres / MySQL のノートキャッシュ DB への接続で、TLS のモードを設定画面から選べるようにする。LAN の外にある DB を使う利用者が、サーバー証明書を検証して、能動的な中間者攻撃からノートのキャッシュと DB パスワードを守れるようにする。

成功の条件:

- 設定画面で、TLS のモードを 4 つから選べる。Postgres と MySQL / MariaDB で同じ選択肢・同じ意味にする。
- 既定は現状の `Prefer` のまま。既存の設定(`tls` を持たない JSON)は、何も変えずに同じ挙動で動く。
- 検証系のモードでは、証明書が信頼できない・ホスト名が合わない接続を**拒否**する。平文や検証なしへ落ちない。
- デスクトップ(Linux / macOS / Windows)では、OS のストアに入れた私的 CA を信頼する(#539 の REST / WebSocket と同じ)。
- 任意で CA 証明書(PEM)を設定に保存でき、OS のストアに加えて信頼される。Android ではこれが唯一の CA の渡し方。
- 検証に失敗した接続エラーが、接続不能(タイムアウトなど)と区別できる文面で出る。

含まないもの:

- Android で OS の CA(システム CA・ユーザー CA)を DB 接続に使うこと(下の「Android」)。JNI で `AndroidCAStore` から PEM を取り出して sqlx に渡す実装が別途要るため、別 Issue にする。
- クライアント証明書(`ssl_client_cert` / `ssl_client_key`)。
- 起動時に接続できなかったときの扱いの変更(現状どおり SQLite にフォールバックする。検証失敗でも平文の DB へは落ちない)。
- 設定のエクスポート・インポート(`cache_backend` は端末固有の項目として、元から含めない)。

## 現状

- `PostgresBackend::connect` は `PgSslMode::Prefer`、`MySqlBackend::connect` は `MySqlSslMode::Preferred` に固定(`store/postgres_backend.rs`、`store/mysql_backend.rs`)。
- `CacheBackendConfig`(`domain/cache_backend.rs`)は `Postgres { host, port, database, user }` / `MySql { … }`。設定 JSON(`SettingsData.cache_backend`)に保存され、パスワードだけがキーリングに入る。エクスポートには含まれず、インポートでは現在の値を維持する。
- sqlx 0.9 の `tls-rustls` は `tls-rustls-ring-webpki` に展開され、信頼するルートは Mozilla 同梱ルート(`webpki-roots`)だけ。OS のストアは見ない。#539 は sqlx を対象外にした。
- sqlx は検証器を差し込む口を持たない。ルートの出所は Cargo の feature で決まり、`rustls-native-certs` の feature があると OS のストアを読む(`import_root_certs`)。追加の CA は `ssl_root_cert_from_pem`(Postgres)/ `ssl_ca_from_pem`(MySQL)で、読み込んだルートに**足される**。
- 検証の有無(sqlx の実装、`connection/tls.rs`):

  | モード | 証明書の検証 | ホスト名の検証 |
  |---|---|---|
  | Postgres `Prefer` / `Require`、MySQL `Preferred` / `Required` | しない | しない |
  | Postgres `VerifyCa`、MySQL `VerifyCa` | する | しない |
  | Postgres `VerifyFull`、MySQL `VerifyIdentity` | する | する |

  Postgres `Require` の rustdoc には「root CA があれば `VerifyCa` と同じ」とあるが、コード上は検証しない(`accept_invalid_certs = !VerifyCa/VerifyFull`)。実 DB のテストで確かめる。
- sqlx のプールは、TLS のエラー(`sqlx::Error::Tls`)をリトライせずそのまま返す。接続拒否だけが 5 秒のタイムアウトまでリトライされ、`PoolTimedOut` になる。つまり、検証失敗は原因つきで取れる。
- `PgConnectOptions::new()` は `PGSSLMODE` / `PGSSLROOTCERT` などの環境変数を読む。モードと CA は設定で必ず明示的に上書きする(環境変数に左右されない)。

## 設計

### 型(`domain/cache_backend.rs`)

```rust
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DbTlsMode {
    #[default] Prefer,   // 検証なし。TLS が使えれば使い、使えなければ平文(現状)
    Require,             // TLS 必須。証明書は検証しない
    VerifyCa,            // TLS 必須 + 証明書(CA)を検証。ホスト名は見ない
    VerifyFull,          // TLS 必須 + 証明書と、接続先のホスト名を検証
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DbTls {
    pub mode: DbTlsMode,
    /// 追加で信頼する CA 証明書(PEM)。検証系のモードだけで使う。
    #[serde(default)] pub ca_pem: Option<String>,
}
```

`CacheBackendConfig::Postgres` / `MySql` に `#[serde(default)] tls: DbTls` を足す。`tls` が無い既存の JSON は `DbTls::default()` = `Prefer` + CA なしになり、挙動が変わらない。生成される TS では `tls` は省略可能になるので、フロントは `lib/` の既定値補完(`withDbTlsDefaults`)を通して使う(`speechDefaults.ts` と同じ作法)。

`CacheBackendConfig` を分解している箇所(`lib.rs` の起動処理、`commands/cache_backend.rs`、テスト)と、`PostgresConnectParams` / `MySqlConnectParams`(`tls: DbTls` を足す)が影響を受ける。

### 接続(`store/postgres_backend.rs` / `store/mysql_backend.rs`)

`DbTlsMode` から次のように対応づける。対応表は `domain` に純粋関数として置き、バックエンドごとの変換は各ファイルで行う。

| `DbTlsMode` | `PgSslMode` | `MySqlSslMode` |
|---|---|---|
| `Prefer` | `Prefer` | `Preferred` |
| `Require` | `Require` | `Required` |
| `VerifyCa` | `VerifyCa` | `VerifyCa` |
| `VerifyFull` | `VerifyFull` | `VerifyIdentity` |

- `ca_pem` は `VerifyCa` / `VerifyFull` のときだけ `ssl_root_cert_from_pem` / `ssl_ca_from_pem` に渡す。`Prefer` / `Require` では渡さない。ただし `PgConnectOptions::new()` が環境変数 `PGSSLROOTCERT` を読むので、渡さないだけでは環境変数の CA が残りうる。`Require` は sqlx のコード上は CA があっても検証しないため結果は変わらないが、残るかどうかと、残る場合にそれを打ち消す方法は、計画の最初に確認する(下の「計画の最初に確認すること」)。
- `ca_pem` は、保存する前に検証する(後述)。接続時には、その検証済みの文字列をそのまま渡す。
- 接続エラーの扱い: `connect()` が受けた `sqlx::Error::Tls(_)`(サーバーが TLS を断った場合など)と、rustls のエラーを包んだ `sqlx::Error::Io`(証明書の検証失敗。実 DB のテストで判明)は、`Error::Db("TLS error: …")` として、`database error: …` とは別の文面にする(`From<sqlx::Error>` の一括変換より前に分ける)。`Error` に新しい variant は足さない(全モジュールの `match` に波及するため)。`commands/cache_backend.rs` の `failed to connect to …: {e}` はそのまま使えるが、UI が「検証失敗」と「接続不能」を見分けられるよう、文面に `TLS error:` を含める(`Error::Db` の表示は `db error: TLS error: …` になり、コマンドが `failed to connect to …: ` を前置するので、先頭一致ではなく部分一致で見分ける)。

### sqlx のルート(`Cargo.toml`)

`sqlx` の feature を `tls-rustls`(= `tls-rustls-ring-webpki`)から `tls-rustls-ring-native-roots` に変える。ルートは OS のストア(`rustls-native-certs`)だけになり、Mozilla 同梱ルートの下限が無くなる。

- `Prefer` / `Require` は証明書を検証しないのでルートを使わない。この feature の変更は、検証系のモードを選んだときだけ効く。
- 暗号プロバイダは `ring` のまま(`tls-rustls-ring-native-roots` が `rustls/ring` を指す)。`aws-lc-sys` を増やさない。
- `rustls-native-certs` は `Cargo.lock` に既にある(0.8.x)。`Cargo.toml` のコメント(sqlx の行)と `tls.rs` / CLAUDE.md の「`sqlx` は `webpki-roots` のまま」の記述は、この変更で意味が変わるので書き換える。
- Linux で OS の CA バンドルが無い環境は、`tls::preflight()` が起動時に止めるので、sqlx 側の新しい失敗経路は増えない(reqwest 0.13 が先に落ちる)。

### Android

> **更新(Issue #741)**: この節の「Android は検証系のモードで PEM 必須」は、`os_ca.rs`(JNI で `AndroidCAStore` から OS の CA を取り出す)で解消した。また、ユーザー CA の置き場所が「アプリから読めない」という記述は、`run-as` で測った誤りだった(実プロセスはグループ `everybody` を持つ)。詳細は `2026-12-03-issue-741-android-os-ca-design.md`。

sqlx の `rustls-native-certs` は `openssl-probe` で CA の場所を探す。Android での探索先は Termux のパスだけ、ディレクトリは Linux 共通の `/etc/ssl/certs` で、Android の実際のシステムストア(`/system/etc/security/cacerts/`)は探さない。ユーザー CA はアプリが直接読める場所に無く(AOSP の仕様としての理解。実装前にエミュレーターで確かめる)、Java の API 経由でしか取れない。#539 の REST / WebSocket が OS の CA を使えるのは Kotlin 製の検証器(`rustls-platform-verifier`)が JNI でそれを呼ぶからで、sqlx にはその口が無い。

そのため Android では、OS のルートは空のままになり、検証系のモードは CA(PEM)を入力しないと必ず失敗する。対応:

- Rust: `cfg(target_os = "android")` のビルドでは、検証系のモードで `ca_pem` が空なら、接続を試さずに `Error::Invalid("CA certificate (PEM) is required on Android")` を返す(必ず失敗する接続を 5 秒待たせない)。
- UI: スマホ(`isMobilePlatform`)では、検証系のモードを選んだとき「Android では OS の CA を使えません。CA 証明書(PEM)を入力してください」と表示し、PEM が空なら保存ボタンを押せなくする。
- JNI で `AndroidCAStore` を PEM にして渡す実装は別 Issue にする。Kotlin 側の取り出し、JNI の受け口、Android での確認が別の作業になるため。

### CA(PEM)の検証と保存

- `domain` に `validate_ca_pem(&str) -> Result<Option<String>>` を置く。前後の空白だけなら `None`(未設定)。`rustls::pki_types::CertificateDer::pem_slice_iter` で 1 件以上の証明書として読めなければ `Error::Invalid`。`PRIVATE KEY` を含む場合も拒否する(秘密鍵を設定 JSON に保存しないため)。
- `set_cache_backend` が、接続する前にこれを呼ぶ。失敗したらバックエンドも設定も変えない。
- 保存先は設定 JSON(`SettingsData.cache_backend`)。CA 証明書は公開情報なのでキーリングには入れない。パスワードは従来どおりキーリング。エクスポート・インポートの扱いは変えない(`cache_backend` は元から含めない)。
- `SettingsStore::save_cache_backend` は既に `update` を通っている。変更は型だけで、`update_ops` のテストの引数に `tls` を足す。

### UI(`ui/settings/CacheBackendSettings.svelte`)

- PostgreSQL / MySQL のとき、パスワードの下に「TLS」の選択を置く。選択肢と説明:
  - 検証なし(既定): 「TLS が使えれば使います。証明書は確認しません。LAN 内の DB 向けです。」
  - TLS 必須(検証なし): 「TLS が使えなければ接続しません。証明書は確認しません。盗聴は防げますが、中間者攻撃は防げません。」
  - 証明書を検証: 「証明書が信頼できる CA のものか確認します。ホスト名は確認しません。」
  - 証明書とホスト名を検証: 「証明書と、接続先のホスト名が合っているか確認します。LAN の外の DB にはこれを推奨します。」
- 検証系の 2 つを選んだときだけ、「CA 証明書(PEM)」のテキストエリアと、デスクトップ向けの「ファイルから読み込む」(`<input type="file" accept=".pem,.crt,.cer">` を `file.text()` で読む。WebKitGTK でのファイル選択の動作は実装で確かめる)を出す。説明: 「OS のストアにある CA に加えて信頼します。私的 CA を OS に入れていない場合に使います。」
- 接続エラーの表示(`lib/dbTls.ts` の `dbErrorLabel`): 文面が `TLS error:` を含むときは「TLS の接続に失敗しました: …」(証明書の検証の失敗だけでなく、サーバーが TLS に対応していない場合も含む)、`invalid:` で始まるとき(接続を試す前に弾いた CA の PEM などの入力の誤り)は「入力内容を確認してください: …」、それ以外は「接続に失敗しました: …」と出し、見分けられるようにする。CA ファイルを読めなかったときは、接続の失敗とは別に、ファイルの欄の下に理由を出す。
- 既存の「保存して切り替え」の流れ(接続確認 → 成功したら切り替え)は変えない。

### ドキュメント

- `docs/guide/user-guide.md` の「データ」設定の説明に、TLS のモードの意味、CA の指定、Android の制限を足す。
- `CLAUDE.md` の `store/` と `tls.rs` の説明にある「sqlx は webpki-roots のまま」を、新しい構成(OS のストア + 任意の PEM)に更新する。

## テスト

- **単体**(Rust):
  - `DbTlsMode` → `PgSslMode` / `MySqlSslMode` の対応表(4 モード × 2)。
  - `tls` を持たない既存の JSON が `Prefer` + CA なしで読め、保存して読み直しても同じ(`settings.rs` の既存テストを拡張)。
  - `validate_ca_pem`: 空白だけ、有効な PEM、複数件の PEM、証明書でない文字列、`PRIVATE KEY` を含む入力。
  - Android(`cfg`)の「検証系 + PEM なし」は、接続前に `Error::Invalid`。純粋な判定関数に切り出して、デスクトップのテストでも検証する。
- **実 DB**(`#[ignore]`、`cargo test --lib postgres_ -- --ignored --test-threads=2` / `mysql_`): 使い捨ての CA とサーバー証明書をテストの中で作り(`rcgen` を dev-dependency に足す)、TLS を有効にしたコンテナへ接続する。
  - `Require`: 私的 CA でも成功する(検証しない)。
  - `VerifyCa` + 正しい CA(PEM): 成功。`VerifyCa` + CA なし、または別の CA: 失敗し、エラーの文面が `TLS error:` を含む。
  - `VerifyFull`: 証明書の SAN が `127.0.0.1` を含むときは成功。含まない(別の名前だけ)ときは失敗し、`VerifyCa` なら通る(ホスト名の検証の有無の差を確かめる)。
  - `Prefer` + TLS 無効の DB: 従来どおり平文で成功する(後方互換)。
  - Postgres の `Require` + CA あり: コード上は検証しないはずだが、実際に私的 CA で通ることを確かめる。
  - コンテナに証明書を渡す方法(Postgres は鍵のパーミッションと所有者が厳しい)は、計画で確かめる。MariaDB(`TSUMUGI_TEST_MYSQL_PORT`)でも同じテストが通るか確認する。
- **フロント**(Vitest): TLS モードの選択で PEM 欄が出る・消える、保存時に `tls` が渡る、`TLS error:` の文面を見分ける、スマホで PEM が空のとき保存が押せない。
- **OS のストア**(Linux): `SSL_CERT_FILE` で私的 CA を渡し、PEM を入力しなくても `VerifyFull` が通ること(sqlx が OS のストアを読むこと)を実 DB のテストで確かめる。
- **Android**: `cargo check --lib --target aarch64-linux-android` でビルドが通ること(CI の `android-build` ジョブ)。エミュレーターで、PEM を入力した `VerifyFull` の接続が通ることと、PEM なしの検証系が即座に `Invalid` になることを確かめる。

## 計画の最初に確認したこと(結果)

- `webpki-roots` は `tokio-tungstenite` が引くので依存木に残る。sqlx のルート選択は、`rustls-native-certs` の feature があれば `import_root_certs` がそちらになり、sqlx 側は OS のストアだけになる(`cargo tree` で `sqlx-core` が `rustls-native-certs` に依存することを確認。`aws-lc-sys` は増えない)。Android(`aarch64-linux-android`)のビルドも通る。
- `PgConnectOptions::new()` は `PGSSLROOTCERT` / `PGSSLMODE` などの環境変数を読み、API で打ち消せない(`ssl_root_cert` は `pub(crate)`)。`Prefer` / `Require` は sqlx のコード上、証明書を検証しないので CA は使われない。検証系のモードで、ユーザー自身が設定した `PGSSLROOTCERT` が信頼に足されるのは Postgres の標準の挙動であり、打ち消さない(`PostgresBackend::connect` のコメントに残した)。
- `rcgen` 0.14.10(`ring` のみ)で、CA とサーバー証明書をテストの中で作れる。`aws-lc-sys` は増えない。
- Postgres のコンテナは、エントリポイントを `sh` にして、証明書のコピー・`chown postgres`・`chmod 600` をしてから `docker-entrypoint.sh` を実行する(`with_copy_to` は root 所有で、Postgres が鍵の所有者を検査するため)。MySQL / MariaDB は `--ssl-ca` / `--ssl-cert` / `--ssl-key` を渡すだけで足りる。TLS 無しは `--skip-ssl`。MySQL 8.1 と MariaDB 11.4 の両方で、実 DB のテストが通る。
- sqlx は、証明書の検証失敗(信頼できない CA・ホスト名の不一致)を `sqlx::Error::Tls` ではなく、rustls のエラーを包んだ `sqlx::Error::Io` で返す。`Error::from_db_connect` は、この `Io` も TLS の失敗として `TLS error:` を付ける(実 DB のテストで判明)。
- `<input type="file">` は、jsdom のテストでは動作を確かめられない。実機(WebKitGTK、Android の WebView)の確認は、最終確認で行う。
- Android で sqlx(`rustls-native-certs` 0.8.4 + `openssl-probe` 0.2.1)が OS の CA を読めないことを、エミュレーター(API 34、x86_64)で実測した。アプリと同じクレートの検査用バイナリでは、`load_native_certs()` が 0 件(エラーなし)で、`/system/etc/security/cacerts` と `/apex/com.android.conscrypt/cacerts` に 134 件あるのに探索先に入っていない(`openssl_probe::probe()` は空)。システム CA のディレクトリはアプリの uid からも読めるので、`SSL_CERT_DIR` でそのディレクトリを指すと 134 件読める(今回は使っていない)。ユーザー CA の置き場所 `/data/misc/user/0`(`drwxr-x--- system everybody`)は、アプリの uid(`run-as`)から、中のファイルが 0644 でも `Permission denied` で、読めない。したがって、検証系のモードでユーザー CA を使えるようにするには、JNI で `AndroidCAStore` から取り出す実装が要る。システム CA だけなら、起動時に `SSL_CERT_DIR` を設定する方法もあるが、今回は含めない。
