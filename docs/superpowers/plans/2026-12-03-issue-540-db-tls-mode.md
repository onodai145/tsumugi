# DB キャッシュの TLS モード(Issue #540)Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Postgres / MySQL のキャッシュ DB への接続で、TLS のモード(検証なし・TLS 必須・証明書を検証・証明書とホスト名を検証)と、検証に使う CA(PEM)を、設定画面から選べるようにする。

**Architecture:** `CacheBackendConfig` の `Postgres` / `MySql` に `tls: DbTls`(`mode` + 任意の `ca_pem`)を足す。`tls` が無い既存の設定 JSON は `Prefer` として読み、挙動を変えない。各バックエンドは `DbTlsMode` を sqlx の `PgSslMode` / `MySqlSslMode` に対応づけ、検証系のモードでだけ `ca_pem` を sqlx に渡す。sqlx の feature を `tls-rustls-ring-native-roots` に変えて、デスクトップでは OS のストアの CA を信頼する。Android は sqlx が OS の CA を読めないので、検証系のモードは PEM を必須にする。

**Tech Stack:** Rust(`sqlx` 0.9、`rustls` 0.23 の `pki_types`、`tauri-specta`)、テスト用に `rcgen` 0.14 と `testcontainers-modules`、Svelte 5 + Vitest。

**Spec:** `docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md`

## Global Constraints

- 既定は `Prefer`(Postgres `PgSslMode::Prefer`、MySQL `MySqlSslMode::Preferred`)。`tls` を持たない既存の設定 JSON は、何も変えずに同じ挙動で動く。
- 4 つのモードの対応(Postgres / MySQL): `Prefer` → `Prefer` / `Preferred`、`Require` → `Require` / `Required`、`VerifyCa` → `VerifyCa` / `VerifyCa`、`VerifyFull` → `VerifyFull` / `VerifyIdentity`。
- `ca_pem` は検証系(`VerifyCa` / `VerifyFull`)のときだけ sqlx に渡す。保存前に「証明書として 1 件以上読める」ことを確かめ、`PRIVATE KEY` を含む入力は拒否する。保存先は設定 JSON(キーリングには入れない)。
- 検証系のモードは、平文にも検証なしにも落ちない。起動時に接続できなければ従来どおり SQLite にフォールバックする(平文の DB へは落ちない)。
- TLS のエラー(`sqlx::Error::Tls`)は、`Error::Db` の文面に `TLS error:` を含めて、接続不能(タイムアウトなど)と区別できるようにする。`Error` に新しい variant は足さない。
- Android(`cfg(target_os = "android")`)では、検証系のモードで `ca_pem` が空なら、接続を試さずに `Error::Invalid` を返す。
- `Cargo.toml` の `sqlx` は `tls-rustls`(= `tls-rustls-ring-webpki`)から `tls-rustls-ring-native-roots` に変える。暗号プロバイダは `ring` のまま(`aws-lc-sys` を増やさない)。
- コミットメッセージは件名 1 行だけ(本文なし)。Conventional Commits 形式(`type(scope): 件名`)。末尾に `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>` を付ける。`--no-verify` は使わない。コミットが失敗したら止めて報告する(リトライしない)。
- `cd src-tauri && cargo +stable fmt --all` をコミット前に実行する。`cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings` は push の前に通す。
- 実 DB のテストは `#[ignore]`。`--test-threads=2` で流し、コンテナは `docker rm -fv <id>`(`-v` 必須)で掃除する。`frontend/dist` が無いと `cargo` のビルドが通らない場合は、`cd frontend && pnpm build` を先に実行する。
- ブランチは `feat/issue-540-db-tls-mode`(作成済み)。`main` には直接コミットしない。

## Review Focus

- 古い設定 JSON(`tls` なし)を読んで、保存して、読み直しても `Prefer` のまま変わらない(Task 2)。
- PEM 欄に、秘密鍵や、証明書でない文字列を貼ったときに、保存されずエラーになる(Task 1)。
- `VerifyCa` では通るが `VerifyFull` では落ちる、ホスト名の合わない証明書(Task 4、Task 5)。
- 信頼できない CA(CA なし、別の CA)の証明書を、検証系のモードが必ず拒否する(Task 4、Task 5)。
- TLS を有効にしていない DB に `Require` で繋ぐと失敗する。`Prefer` は従来どおり通る(Task 4、Task 5)。

---

## File Structure

| ファイル | 役割 |
|---|---|
| `src-tauri/src/domain/db_tls.rs`(新規) | `DbTlsMode`、`DbTls`、PEM の検証、Android の PEM 必須判定。sqlx には依存しない |
| `src-tauri/src/domain/cache_backend.rs` | `Postgres` / `MySql` に `tls` を足し、`with_validated_tls` を持つ |
| `src-tauri/src/error.rs` | `Error::from_db_connect`(TLS エラーの印を付ける) |
| `src-tauri/src/store/postgres_backend.rs` / `mysql_backend.rs` | モードの対応表、`ca_pem` の受け渡し、接続エラーの変換 |
| `src-tauri/src/commands/cache_backend.rs`、`src-tauri/src/lib.rs` | `tls` を通す。保存前に検証する |
| `src-tauri/src/tls_testutil.rs`(新規、`cfg(test)`) | テスト用の使い捨て CA とサーバー証明書(`rcgen`) |
| `frontend/src/lib/dbTls.ts`(新規) | モードの文言、既定値の補完、TLS エラーの判定 |
| `frontend/src/ui/settings/CacheBackendSettings.svelte` | TLS の選択、PEM 欄、エラー表示 |

---

### Task 1: `DbTls` の型と PEM の検証(domain)

**Files:**
- Create: `src-tauri/src/domain/db_tls.rs`
- Create: `src-tauri/src/tls_testutil.rs`
- Modify: `src-tauri/src/domain/mod.rs`(`mod db_tls;` と `pub use`)
- Modify: `src-tauri/src/lib.rs:7-8` 付近(`#[cfg(test)] mod tls_testutil;`)
- Modify: `src-tauri/Cargo.toml`(`[dev-dependencies]` に `rcgen`)

**Interfaces:**
- Produces:
  - `pub enum DbTlsMode { Prefer, Require, VerifyCa, VerifyFull }`(`Default` = `Prefer`、`Copy`、serde `camelCase`)と `DbTlsMode::verifies(self) -> bool`
  - `pub struct DbTls { pub mode: DbTlsMode, pub ca_pem: Option<String> }`(`Default`、`#[serde(default)]`、serde `camelCase`)
  - `DbTls::validated(self, android: bool) -> crate::error::Result<DbTls>`(PEM を検証して前後の空白を落とす。`android` で検証系 + PEM なしなら `Error::Invalid`)
  - `DbTls::ca_pem_for_connect(&self) -> Option<&str>`(検証系のときだけ `ca_pem` を返す)
  - `crate::tls_testutil::TestPki { pub ca_pem: String, pub server_cert_pem: String, pub server_key_pem: String }` と `TestPki::new(sans: &[&str]) -> TestPki`、`TestPki::unrelated_ca_pem() -> String`

- [ ] **Step 1: `rcgen` を dev-dependency に足す**

`src-tauri/Cargo.toml` の `[dev-dependencies]`(`testcontainers-modules` の行、152 行目付近)に追加する。`ring` だけを使い、`aws-lc-sys` の C ビルドを増やさない。

```toml
# テスト用の使い捨て CA とサーバー証明書(Issue #540)。暗号は ring だけ(aws-lc-sys を増やさない)。
rcgen = { version = "0.14", default-features = false, features = ["crypto", "pem", "ring"] }
```

- [ ] **Step 2: テスト用の証明書の補助を書く**

`src-tauri/src/tls_testutil.rs`:

```rust
//! TLS のテスト用の補助(Issue #540)。使い捨ての CA と、その CA が署名したサーバー証明書を作る。

use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair};

pub(crate) struct TestPki {
    /// CA 証明書(PEM)。`DbTls::ca_pem` に渡す。
    pub ca_pem: String,
    pub server_cert_pem: String,
    pub server_key_pem: String,
}

fn ca(name: &str) -> (CertificateParams, KeyPair) {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.distinguished_name.push(DnType::CommonName, name);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    (params, KeyPair::generate().unwrap())
}

impl TestPki {
    /// `sans` は、サーバー証明書の SAN(DNS 名か IP アドレスの文字列)。
    pub(crate) fn new(sans: &[&str]) -> Self {
        let (ca_params, ca_key) = ca("tsumugi-test-ca");
        let ca_cert = ca_params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(ca_params, ca_key);

        let server_key = KeyPair::generate().unwrap();
        let server_params =
            CertificateParams::new(sans.iter().map(|s| s.to_string()).collect::<Vec<_>>())
                .unwrap();
        let server_cert = server_params.signed_by(&server_key, &issuer).unwrap();

        Self {
            ca_pem: ca_cert.pem(),
            server_cert_pem: server_cert.pem(),
            server_key_pem: server_key.serialize_pem(),
        }
    }

    /// 上の CA とは無関係な、別の CA 証明書(PEM)。「別の CA を信頼してもサーバー証明書は通らない」の確認に使う。
    pub(crate) fn unrelated_ca_pem() -> String {
        let (params, key) = ca("tsumugi-unrelated-ca");
        params.self_signed(&key).unwrap().pem()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_pem_for_ca_and_server() {
        let pki = TestPki::new(&["127.0.0.1", "localhost"]);
        assert!(pki.ca_pem.starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(pki.server_cert_pem.starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(pki.server_key_pem.contains("PRIVATE KEY"));
        assert_ne!(pki.ca_pem, TestPki::unrelated_ca_pem());
    }
}
```

`src-tauri/src/lib.rs` の 7-8 行目(`#[cfg(test)] mod csp_config;`)の次に追加:

```rust
#[cfg(test)]
mod tls_testutil;
```

- [ ] **Step 3: 補助のテストが通ることを確かめる**

Run: `cd src-tauri && cargo test --lib tls_testutil -- --nocapture`
Expected: `generates_pem_for_ca_and_server` が PASS。(新しい target ディレクトリでの初回ビルドは 15〜30 分かかる。`rcgen` の API が違ってコンパイルが通らないときは、`~/.cargo/registry/src/*/rcgen-0.14.10/src/certificate.rs` の `signed_by` / `self_signed` の署名に合わせる。)

- [ ] **Step 4: 失敗するテストを書く**

`src-tauri/src/domain/db_tls.rs` を、テストモジュールだけの内容で作る(実装は Step 6 で、このテストモジュールの前に足す。`mod db_tls;` は Step 5 で足すので、まだ足さない)。

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tls_testutil::TestPki;

    fn pem() -> String {
        TestPki::new(&["127.0.0.1"]).ca_pem
    }

    #[test]
    fn default_is_prefer_without_ca() {
        let t = DbTls::default();
        assert_eq!(t.mode, DbTlsMode::Prefer);
        assert_eq!(t.ca_pem, None);
    }

    #[test]
    fn only_verify_modes_verify() {
        assert!(!DbTlsMode::Prefer.verifies());
        assert!(!DbTlsMode::Require.verifies());
        assert!(DbTlsMode::VerifyCa.verifies());
        assert!(DbTlsMode::VerifyFull.verifies());
    }

    #[test]
    fn serde_uses_camel_case_and_defaults_missing_fields() {
        let t: DbTls = serde_json::from_str(r#"{"mode":"verifyFull","caPem":"x"}"#).unwrap();
        assert_eq!(t.mode, DbTlsMode::VerifyFull);
        assert_eq!(t.ca_pem.as_deref(), Some("x"));
        // 欠けた項目は既定値。
        let t: DbTls = serde_json::from_str("{}").unwrap();
        assert_eq!(t, DbTls::default());
        let t: DbTls = serde_json::from_str(r#"{"mode":"require"}"#).unwrap();
        assert_eq!(t.ca_pem, None);
    }

    #[test]
    fn validated_accepts_a_certificate_and_trims_it() {
        // `pem()` は呼ぶたびに別の証明書を作るので、1 回だけ作って使い回す。
        let p = pem();
        let padded = format!("\n  {p}  \n");
        let t = DbTls { mode: DbTlsMode::VerifyCa, ca_pem: Some(padded) }
            .validated(false)
            .unwrap();
        assert_eq!(t.ca_pem.as_deref(), Some(p.trim()));
    }

    #[test]
    fn validated_accepts_several_certificates() {
        let two = format!("{}\n{}", pem(), TestPki::unrelated_ca_pem());
        let t = DbTls { mode: DbTlsMode::VerifyCa, ca_pem: Some(two.clone()) }
            .validated(false)
            .unwrap();
        assert_eq!(t.ca_pem.as_deref(), Some(two.trim()));
    }

    #[test]
    fn validated_treats_blank_as_unset() {
        for raw in ["", "   ", "\n\t\n"] {
            let t = DbTls { mode: DbTlsMode::Prefer, ca_pem: Some(raw.into()) }
                .validated(false)
                .unwrap();
            assert_eq!(t.ca_pem, None, "{raw:?}");
        }
    }

    #[test]
    fn validated_rejects_text_without_a_certificate() {
        for raw in ["hello", "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----"] {
            let err = DbTls { mode: DbTlsMode::VerifyCa, ca_pem: Some(raw.into()) }
                .validated(false)
                .unwrap_err();
            assert!(matches!(err, crate::error::Error::Invalid(_)), "{raw:?}: {err}");
        }
    }

    #[test]
    fn validated_rejects_a_private_key_even_next_to_a_certificate() {
        let pki = TestPki::new(&["127.0.0.1"]);
        let raw = format!("{}\n{}", pki.ca_pem, pki.server_key_pem);
        let err = DbTls { mode: DbTlsMode::VerifyCa, ca_pem: Some(raw) }
            .validated(false)
            .unwrap_err();
        assert!(err.to_string().contains("private key"), "{err}");
    }

    #[test]
    fn android_requires_a_ca_for_verify_modes_only() {
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            let err = DbTls { mode, ca_pem: None }.validated(true).unwrap_err();
            assert!(matches!(err, crate::error::Error::Invalid(_)), "{err}");
            // PEM があれば通る。
            DbTls { mode, ca_pem: Some(pem()) }.validated(true).unwrap();
        }
        for mode in [DbTlsMode::Prefer, DbTlsMode::Require] {
            DbTls { mode, ca_pem: None }.validated(true).unwrap();
        }
        // デスクトップでは PEM なしでも通る(OS のストアを使う)。
        DbTls { mode: DbTlsMode::VerifyFull, ca_pem: None }.validated(false).unwrap();
    }

    #[test]
    fn ca_pem_is_passed_to_connect_only_for_verify_modes() {
        let p = pem();
        for (mode, expected) in [
            (DbTlsMode::Prefer, None),
            (DbTlsMode::Require, None),
            (DbTlsMode::VerifyCa, Some(p.as_str())),
            (DbTlsMode::VerifyFull, Some(p.as_str())),
        ] {
            let t = DbTls { mode, ca_pem: Some(p.clone()) };
            assert_eq!(t.ca_pem_for_connect(), expected, "{mode:?}");
        }
    }
}
```

- [ ] **Step 5: 失敗することを確かめる**

`src-tauri/src/domain/mod.rs` の `mod cache_backend;` の次に `mod db_tls;`、`pub use cache_backend::CacheBackendConfig;` の次に `pub use db_tls::{DbTls, DbTlsMode};` を足す。

Run: `cd src-tauri && cargo test --lib domain::db_tls 2>&1 | tail -20`
Expected: コンパイルエラー(`DbTls` / `DbTlsMode` が未定義)。

- [ ] **Step 6: 実装を書く**

`src-tauri/src/domain/db_tls.rs` の先頭(テストモジュールの前)に追加する。

```rust
//! キャッシュ DB(Postgres / MySQL)への接続の TLS 設定(Issue #540)。sqlx には依存しない。
//! sqlx の `PgSslMode` / `MySqlSslMode` への対応は、各バックエンドが持つ。

use crate::error::{Error, Result};
use rustls::pki_types::{pem::PemObject, CertificateDer};
use serde::{Deserialize, Serialize};
use specta::Type;

/// TLS のモード。Postgres と MySQL / MariaDB で同じ意味にする。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DbTlsMode {
    /// TLS が使えれば使い、使えなければ平文(現状。証明書は検証しない)。
    #[default]
    Prefer,
    /// TLS 必須。証明書は検証しない(盗聴は防げるが、中間者攻撃は防げない)。
    Require,
    /// TLS 必須 + 証明書(CA)を検証する。ホスト名は見ない。
    VerifyCa,
    /// TLS 必須 + 証明書と、接続先のホスト名を検証する。
    VerifyFull,
}

impl DbTlsMode {
    /// サーバー証明書を検証するモードか。
    pub fn verifies(self) -> bool {
        matches!(self, DbTlsMode::VerifyCa | DbTlsMode::VerifyFull)
    }
}

/// 接続の TLS 設定。`#[serde(default)]` なので、欠けた項目は既定値(`Prefer` + CA なし)になる。
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DbTls {
    pub mode: DbTlsMode,
    /// 追加で信頼する CA 証明書(PEM)。検証系のモードでだけ使う。OS のストアの CA に足される。
    pub ca_pem: Option<String>,
}

impl DbTls {
    /// 保存・接続の前に呼ぶ。`ca_pem` を検証して前後の空白を落とす(空白だけなら `None`)。
    /// `android` が真で検証系のモードのとき、`ca_pem` が無ければ `Error::Invalid`
    /// (Android は sqlx が OS の CA を読めないので、必ず失敗する接続を待たせない)。
    pub fn validated(mut self, android: bool) -> Result<Self> {
        self.ca_pem = match self.ca_pem.as_deref() {
            Some(raw) => validate_ca_pem(raw)?,
            None => None,
        };
        if android && self.mode.verifies() && self.ca_pem.is_none() {
            return Err(Error::Invalid(
                "CA certificate (PEM) is required on Android when verifying the server certificate"
                    .into(),
            ));
        }
        Ok(self)
    }

    /// sqlx に渡す CA。検証系のモードのときだけ返す(`Prefer` / `Require` は証明書を検証しない)。
    pub fn ca_pem_for_connect(&self) -> Option<&str> {
        if self.mode.verifies() {
            self.ca_pem.as_deref()
        } else {
            None
        }
    }
}

/// CA 証明書(PEM)を検証し、前後の空白を落として返す。空白だけなら `None`。
/// 証明書が 1 件以上読めること。秘密鍵(`PRIVATE KEY`)を含む入力は、設定 JSON に鍵を残さないため拒否する。
fn validate_ca_pem(raw: &str) -> Result<Option<String>> {
    let pem = raw.trim();
    if pem.is_empty() {
        return Ok(None);
    }
    if pem.contains("PRIVATE KEY") {
        return Err(Error::Invalid(
            "CA certificate (PEM) must not contain a private key".into(),
        ));
    }
    let certs = CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| Error::Invalid(format!("invalid CA certificate (PEM): {e}")))?;
    if certs.is_empty() {
        return Err(Error::Invalid(
            "no certificate found in the CA certificate (PEM)".into(),
        ));
    }
    Ok(Some(pem.to_string()))
}
```

- [ ] **Step 7: テストが通ることを確かめる**

Run: `cd src-tauri && cargo test --lib domain::db_tls tls_testutil 2>&1 | tail -20`
Expected: すべて PASS。`rustls::pki_types` が見つからないときは、`rustls` が `pki_types` を再エクスポートしているか(`rustls` 0.23 は `pub use pki_types`)と、`PemObject` のパス(`rustls::pki_types::pem::PemObject`)を `~/.cargo/registry/src/*/rustls-pki-types-1.15.0/src/lib.rs` で確かめて直す。

- [ ] **Step 8: 整形してコミットする**

```bash
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/domain/db_tls.rs src-tauri/src/domain/mod.rs src-tauri/src/tls_testutil.rs src-tauri/src/lib.rs
git commit -m "feat(domain): DB接続のTLS設定(DbTls)とCA(PEM)の検証を追加

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 2: 設定・接続・コマンドに `tls` を通す

**Files:**
- Modify: `src-tauri/src/domain/cache_backend.rs`
- Modify: `src-tauri/src/error.rs`(`Error::from_db_connect`)
- Modify: `src-tauri/src/store/postgres_backend.rs:12-47`
- Modify: `src-tauri/src/store/mysql_backend.rs:13-52`
- Modify: `src-tauri/src/commands/cache_backend.rs`
- Modify: `src-tauri/src/lib.rs:420-470`(起動時の接続)
- Modify: `src-tauri/src/store/settings.rs`(テストの `CacheBackendConfig` 構築 3 箇所 + 新テスト)
- Modify: `frontend/src/bindings/tauri.gen.ts`(`cargo test` が再生成する)
- Modify: `docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md`(文面の「`TLS error:` で始まる」を「含む」に直す)

**Interfaces:**
- Consumes: Task 1 の `DbTls`、`DbTlsMode`、`DbTls::validated`、`DbTls::ca_pem_for_connect`。
- Produces:
  - `CacheBackendConfig::Postgres { host, port, database, user, tls: DbTls }` と `MySql { …, tls: DbTls }`(`tls` は `#[serde(default)]`)
  - `CacheBackendConfig::with_validated_tls(self, android: bool) -> crate::error::Result<Self>`
  - `PostgresConnectParams` / `MySqlConnectParams` に `pub tls: DbTls`
  - `pub(crate) fn pg_ssl_mode(DbTlsMode) -> PgSslMode`(`postgres_backend.rs`)、`pub(crate) fn mysql_ssl_mode(DbTlsMode) -> MySqlSslMode`(`mysql_backend.rs`)
  - `Error::from_db_connect(sqlx::Error) -> Error`

- [ ] **Step 1: 失敗するテストを書く(設定の互換性と変換)**

`src-tauri/src/domain/cache_backend.rs` の末尾に追加:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::DbTlsMode;

    /// `tls` が無い古い設定 JSON は `Prefer` + CA なしで読め、同じ挙動のまま保存し直せる(後方互換)。
    #[test]
    fn legacy_json_without_tls_reads_as_prefer_and_roundtrips() {
        let legacy = r#"{"type":"postgres","host":"db","port":5432,"database":"t","user":"u"}"#;
        let cfg: CacheBackendConfig = serde_json::from_str(legacy).unwrap();
        let CacheBackendConfig::Postgres { tls, .. } = &cfg else {
            panic!("not postgres: {cfg:?}")
        };
        assert_eq!(tls.mode, DbTlsMode::Prefer);
        assert_eq!(tls.ca_pem, None);

        let again: CacheBackendConfig =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(again, cfg);

        let legacy_my = r#"{"type":"mySql","host":"db","port":3306,"database":"t","user":"u"}"#;
        let cfg: CacheBackendConfig = serde_json::from_str(legacy_my).unwrap();
        assert!(matches!(
            cfg,
            CacheBackendConfig::MySql { ref tls, .. } if tls.mode == DbTlsMode::Prefer
        ));
    }

    #[test]
    fn tls_is_serialized_in_camel_case() {
        let cfg = CacheBackendConfig::MySql {
            host: "db".into(),
            port: 3306,
            database: "t".into(),
            user: "u".into(),
            tls: DbTls { mode: DbTlsMode::VerifyFull, ca_pem: Some("x".into()) },
        };
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""tls":{"mode":"verifyFull","caPem":"x"}"#), "{json}");
    }

    #[test]
    fn with_validated_tls_normalizes_postgres_and_mysql_and_leaves_sqlite() {
        let cfg = CacheBackendConfig::Postgres {
            host: "db".into(),
            port: 5432,
            database: "t".into(),
            user: "u".into(),
            tls: DbTls { mode: DbTlsMode::Prefer, ca_pem: Some("  \n ".into()) },
        };
        let CacheBackendConfig::Postgres { tls, .. } = cfg.with_validated_tls(false).unwrap()
        else {
            panic!()
        };
        assert_eq!(tls.ca_pem, None);

        assert_eq!(
            CacheBackendConfig::Sqlite.with_validated_tls(true).unwrap(),
            CacheBackendConfig::Sqlite
        );

        let bad = CacheBackendConfig::MySql {
            host: "db".into(),
            port: 3306,
            database: "t".into(),
            user: "u".into(),
            tls: DbTls { mode: DbTlsMode::VerifyCa, ca_pem: Some("not a pem".into()) },
        };
        assert!(bad.with_validated_tls(false).is_err());
    }
}
```

`src-tauri/src/error.rs` の末尾に追加:

```rust
#[cfg(test)]
mod db_connect_tests {
    use super::*;

    #[test]
    fn tls_errors_are_marked_and_other_errors_are_not() {
        let tls = Error::from_db_connect(sqlx::Error::Tls("bad certificate".into()));
        assert!(tls.to_string().contains("TLS error:"), "{tls}");
        assert!(tls.to_string().contains("bad certificate"), "{tls}");

        let other = Error::from_db_connect(sqlx::Error::PoolTimedOut);
        assert!(!other.to_string().contains("TLS error:"), "{other}");
        assert!(other.to_string().contains("database error:"), "{other}");
    }
}
```

`src-tauri/src/store/postgres_backend.rs` の `mod tests` の先頭(`use super::*;` の後)に追加:

```rust
    #[test]
    fn tls_mode_maps_to_the_matching_pg_ssl_mode() {
        use crate::domain::DbTlsMode;
        assert!(matches!(pg_ssl_mode(DbTlsMode::Prefer), PgSslMode::Prefer));
        assert!(matches!(pg_ssl_mode(DbTlsMode::Require), PgSslMode::Require));
        assert!(matches!(pg_ssl_mode(DbTlsMode::VerifyCa), PgSslMode::VerifyCa));
        assert!(matches!(pg_ssl_mode(DbTlsMode::VerifyFull), PgSslMode::VerifyFull));
    }
```

`src-tauri/src/store/mysql_backend.rs` の `mod tests` の先頭に追加:

```rust
    #[test]
    fn tls_mode_maps_to_the_matching_mysql_ssl_mode() {
        use crate::domain::DbTlsMode;
        assert!(matches!(mysql_ssl_mode(DbTlsMode::Prefer), MySqlSslMode::Preferred));
        assert!(matches!(mysql_ssl_mode(DbTlsMode::Require), MySqlSslMode::Required));
        assert!(matches!(mysql_ssl_mode(DbTlsMode::VerifyCa), MySqlSslMode::VerifyCa));
        assert!(matches!(
            mysql_ssl_mode(DbTlsMode::VerifyFull),
            MySqlSslMode::VerifyIdentity
        ));
    }
```

`src-tauri/src/store/settings.rs` のテスト(1440-1485 行付近の 2 つと、2243 行付近の `update_ops`)で、`CacheBackendConfig::Postgres { … }` の構築に `tls: Default::default(),` を足す。さらに、`cache_backend_postgres_config_persists_across_restart_via_json_file` の直後に追加:

```rust
    /// `tls` を持たない古い設定ファイルを読んでも `Prefer` のまま。保存し直して読み直しても変わらない(Issue #540)。
    #[test]
    fn legacy_settings_file_without_tls_keeps_prefer_after_save_and_reload() {
        use crate::domain::DbTlsMode;
        let path = std::env::temp_dir().join(format!(
            "tsumugi-cache-backend-legacy-{}.json",
            uuid::Uuid::new_v4()
        ));
        let legacy = r#"{"cache_backend":{"type":"postgres","host":"db","port":5432,"database":"t","user":"u"}}"#;
        std::fs::write(&path, legacy).unwrap();

        let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        let loaded = s.load_cache_backend().unwrap();
        assert!(matches!(
            loaded,
            CacheBackendConfig::Postgres { ref tls, .. } if tls.mode == DbTlsMode::Prefer
        ));
        s.save_cache_backend(&loaded).unwrap();
        drop(s);

        let reloaded = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        assert_eq!(reloaded.load_cache_backend().unwrap(), loaded);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn cache_backend_tls_with_ca_persists_via_json_file() {
        use crate::domain::{DbTls, DbTlsMode};
        let path = std::env::temp_dir().join(format!(
            "tsumugi-cache-backend-tls-{}.json",
            uuid::Uuid::new_v4()
        ));
        let cfg = CacheBackendConfig::MySql {
            host: "db.example".into(),
            port: 3306,
            database: "tsumugi".into(),
            user: "app".into(),
            tls: DbTls { mode: DbTlsMode::VerifyFull, ca_pem: Some("PEM-TEXT".into()) },
        };
        {
            let s = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
            s.save_cache_backend(&cfg).unwrap();
        }
        let reloaded = SettingsStore::new(path.clone(), std::env::temp_dir()).unwrap();
        assert_eq!(reloaded.load_cache_backend().unwrap(), cfg);
        std::fs::remove_file(&path).ok();
    }
```

- [ ] **Step 2: 失敗することを確かめる**

Run: `cd src-tauri && cargo test --lib cache_backend 2>&1 | tail -20`
Expected: コンパイルエラー(`tls` フィールド、`with_validated_tls`、`from_db_connect`、`pg_ssl_mode`、`mysql_ssl_mode` が未定義)。

- [ ] **Step 3: `CacheBackendConfig` を変える**

`src-tauri/src/domain/cache_backend.rs` の全体(テストモジュールの前)を次にする。

```rust
use super::DbTls;
use crate::error::Result;
use serde::{Deserialize, Serialize};
use specta::Type;

/// note cacheのバックエンド選択(Issue #115 Phase 2/3)。パスワードはここに含まず、
/// OS keyringへ別途保存する(`session`モジュール参照。Postgres/MySQLで単一スロットを共用)。
/// `tls`(Issue #540)は、無い設定 JSON では既定値(`Prefer` + CA なし = 従来の挙動)になる。
/// CA 証明書は公開情報なので、キーリングではなくここ(設定 JSON)に持つ。
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CacheBackendConfig {
    #[default]
    Sqlite,
    Postgres {
        host: String,
        port: u16,
        database: String,
        user: String,
        #[serde(default)]
        tls: DbTls,
    },
    MySql {
        host: String,
        port: u16,
        database: String,
        user: String,
        #[serde(default)]
        tls: DbTls,
    },
}

impl CacheBackendConfig {
    /// 保存・接続の前に、`tls` の CA(PEM)を検証して正規化する(`DbTls::validated`)。
    pub fn with_validated_tls(self, android: bool) -> Result<Self> {
        Ok(match self {
            CacheBackendConfig::Sqlite => CacheBackendConfig::Sqlite,
            CacheBackendConfig::Postgres { host, port, database, user, tls } => {
                CacheBackendConfig::Postgres {
                    host,
                    port,
                    database,
                    user,
                    tls: tls.validated(android)?,
                }
            }
            CacheBackendConfig::MySql { host, port, database, user, tls } => {
                CacheBackendConfig::MySql {
                    host,
                    port,
                    database,
                    user,
                    tls: tls.validated(android)?,
                }
            }
        })
    }
}
```

(Step 1 で書いたテストモジュールはこの下に残す。)

- [ ] **Step 4: `Error::from_db_connect` を足す**

`src-tauri/src/error.rs` の `impl From<sqlx::Error> for Error { … }` の直後に追加:

```rust
impl Error {
    /// DB への接続時のエラー(Issue #540)。TLS の検証失敗などは `TLS error:` を付けて、
    /// 接続不能(タイムアウトなど)と区別できる文面にする。`Error` の variant は増やさない。
    pub(crate) fn from_db_connect(e: sqlx::Error) -> Self {
        match e {
            sqlx::Error::Tls(_) => Error::Db(format!("TLS error: {e}")),
            e => Error::from(e),
        }
    }
}
```

- [ ] **Step 5: Postgres バックエンドを変える**

`src-tauri/src/store/postgres_backend.rs` の `use` と `PostgresConnectParams`、`connect` を次に変える(`ensure_schema` 以降は変えない)。

```rust
use crate::domain::{DbTls, DbTlsMode};
use crate::error::{Error, Result};
use sea_query::{ColumnDef, Index, IndexOrder, PostgresQueryBuilder, Table};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::Executor;

pub(crate) struct PostgresConnectParams {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
    pub tls: DbTls,
}

/// 設定の TLS モードを sqlx のモードに対応づける(Issue #540)。
pub(crate) fn pg_ssl_mode(mode: DbTlsMode) -> PgSslMode {
    match mode {
        DbTlsMode::Prefer => PgSslMode::Prefer,
        DbTlsMode::Require => PgSslMode::Require,
        DbTlsMode::VerifyCa => PgSslMode::VerifyCa,
        DbTlsMode::VerifyFull => PgSslMode::VerifyFull,
    }
}

pub(crate) struct PostgresBackend {
    pool: sqlx::PgPool,
}

impl PostgresBackend {
    /// Postgresへ接続する。TLSモードは設定(`params.tls`)で選ぶ。既定は`Prefer`(Issue #540)で、
    /// TLS未設定のLAN/ホームラボのDBへ繋げなくならないよう、既定は証明書を検証しない。
    /// 検証系のモード(`VerifyCa`/`VerifyFull`)では、OSのストアのCAに加えて`params.tls.ca_pem`を信頼する。
    /// `PgConnectOptions::new()`は`PGSSLROOTCERT`などの環境変数も読む。ユーザー自身が設定した
    /// CAが信頼に足されるだけなので、打ち消さない。
    pub(crate) async fn connect(params: &PostgresConnectParams) -> Result<Self> {
        let mut opts = PgConnectOptions::new()
            .host(&params.host)
            .port(params.port)
            .database(&params.database)
            .username(&params.user)
            .password(&params.password)
            .ssl_mode(pg_ssl_mode(params.tls.mode));
        if let Some(pem) = params.tls.ca_pem_for_connect() {
            opts = opts.ssl_root_cert_from_pem(pem.as_bytes().to_vec());
        }
        // 起動パス(`lib.rs::run()`内の`block_on`)からも呼ばれるため、sqlxの既定30秒だと
        // 到達不能/誤設定ホストでアプリの起動が最大30秒ブロックされうる。5秒に短縮する。
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect_with(opts)
            .await
            .map_err(Error::from_db_connect)?;
        ensure_schema(&pool).await?;
        Ok(Self { pool })
    }

    #[cfg(test)]
    pub(crate) fn pool(&self) -> &sqlx::PgPool {
        &self.pool
    }
}
```

既存の `use crate::error::Result;` は上の `use crate::error::{Error, Result};` に置き換える(重複させない)。テストの `backend()`(1620 行付近)の `PostgresConnectParams { … }` に `tls: Default::default(),` を足す。

- [ ] **Step 6: MySQL バックエンドを変える**

`src-tauri/src/store/mysql_backend.rs` の `use`、`MySqlConnectParams`、`connect` を次に変える。

```rust
use crate::domain::{DbTls, DbTlsMode};
use crate::error::{Error, Result};
use sea_query::{Alias, ColumnDef, Index, IndexOrder, MysqlQueryBuilder, Table};
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlSslMode};
use sqlx::Executor;

pub(crate) struct MySqlConnectParams {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
    pub tls: DbTls,
}

/// 設定の TLS モードを sqlx のモードに対応づける(Issue #540)。
pub(crate) fn mysql_ssl_mode(mode: DbTlsMode) -> MySqlSslMode {
    match mode {
        DbTlsMode::Prefer => MySqlSslMode::Preferred,
        DbTlsMode::Require => MySqlSslMode::Required,
        DbTlsMode::VerifyCa => MySqlSslMode::VerifyCa,
        DbTlsMode::VerifyFull => MySqlSslMode::VerifyIdentity,
    }
}

pub(crate) struct MySqlBackend {
    pool: sqlx::MySqlPool,
}

impl MySqlBackend {
    /// MySQLへ接続する。TLSモードは設定(`params.tls`)で選ぶ。既定は`Preferred`(Issue #540)で、
    /// 証明書は検証しない(`PostgresBackend::connect`と同じ理由・同じ規約)。
    /// 検証系のモードでは、OSのストアのCAに加えて`params.tls.ca_pem`を信頼する。
    pub(crate) async fn connect(params: &MySqlConnectParams) -> Result<Self> {
        let mut opts = MySqlConnectOptions::new()
            .host(&params.host)
            .port(params.port)
            .database(&params.database)
            .username(&params.user)
            .password(&params.password)
            .ssl_mode(mysql_ssl_mode(params.tls.mode));
        if let Some(pem) = params.tls.ca_pem_for_connect() {
            opts = opts.ssl_ca_from_pem(pem.as_bytes().to_vec());
        }
        // 起動パス(`lib.rs::run()`内の`block_on`)からも呼ばれるため、sqlxの既定30秒だと
        // 到達不能/誤設定ホストでアプリの起動が最大30秒ブロックされうる。5秒に短縮する
        // (`PostgresBackend::connect`と同じ規約)。
        let pool = MySqlPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect_with(opts)
            .await
            .map_err(Error::from_db_connect)?;
        ensure_schema(&pool).await?;
        Ok(Self { pool })
    }

    #[cfg(test)]
    pub(crate) fn pool(&self) -> &sqlx::MySqlPool {
        &self.pool
    }
}
```

既存の `use crate::error::Result;` は置き換える。テストの `MySqlConnectParams { … }`(`backend_on_external_server` と `backend()` の 2 箇所)に `tls: Default::default(),` を足す。

- [ ] **Step 7: コマンドと起動処理を変える**

`src-tauri/src/commands/cache_backend.rs` の `set_cache_backend` を変える。先頭で正規化し、`Postgres` / `MySql` のパターンに `tls` を足して `params` に渡す。

```rust
#[tauri::command]
#[specta::specta]
pub async fn set_cache_backend(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    config: CacheBackendConfig,
    password: Option<String>,
) -> Result<(), String> {
    // CA(PEM)を検証して正規化する(Issue #540)。接続する前に、不正な入力と Android の PEM 必須を弾く。
    // 失敗したらバックエンドも設定も変えない。保存するのは、この正規化後の値。
    let config = config
        .with_validated_tls(cfg!(target_os = "android"))
        .map_err(|e| e.to_string())?;
    let new_backend: std::sync::Arc<dyn crate::store::note_cache::NoteCacheBackend> = match &config
    {
```

`Postgres` の腕を次にする(`MySql` も同様に `MySqlConnectParams` へ)。

```rust
        CacheBackendConfig::Postgres {
            host,
            port,
            database,
            user,
            tls,
        } => {
            let password = password.ok_or("password is required for Postgres backend")?;
            let params = crate::store::postgres_backend::PostgresConnectParams {
                host: host.clone(),
                port: *port,
                database: database.clone(),
                user: user.clone(),
                password: password.clone(),
                tls: tls.clone(),
            };
```

`src-tauri/src/lib.rs` の起動処理(420 行付近と 446 行付近)の分解パターンを `{ host, port, database, user, tls }` にし、`PostgresConnectParams { host, port, database, user, password, tls }` / `MySqlConnectParams { host, port, database, user, password, tls }` に変える。

- [ ] **Step 8: spec の文面を直す**

`docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md` の「接続エラーの表示」の項(UI の節)にある「文面が `TLS error:` で始まるとき」を「文面が `TLS error:` を含むとき」に直す。「接続(`store/postgres_backend.rs` …)」の節の「文面の先頭に `TLS error:` を付ける」は「文面に `TLS error:` を含める」に直す。理由: `Error::Db` の表示は `db error: TLS error: …` になり、コマンドがさらに `failed to connect to Postgres: ` を前置するため、先頭一致にはならない。

- [ ] **Step 9: テストが通ることを確かめる**

Run: `cd src-tauri && cargo test --lib 2>&1 | tail -30`
Expected: 全体が PASS(実 DB の `#[ignore]` は走らない)。`generates_frontend_bindings` が `frontend/src/bindings/tauri.gen.ts` を再生成し、`CacheBackendConfig` に `tls?: DbTls` が入り、`DbTls` / `DbTlsMode` の型が増える。

Run: `git diff --stat frontend/src/bindings/tauri.gen.ts && grep -n "DbTls" frontend/src/bindings/tauri.gen.ts | head`
Expected: `DbTlsMode = "prefer" | "require" | "verifyCa" | "verifyFull"` と、`DbTls` の型が見える。`DbTls` の各項目が省略可能(`mode?: DbTlsMode; caPem?: string | null`)になるかは、specta rc.25 が構造体全体の `#[serde(default)]` をどう出すかによる(未確認)。**生成された実際の型を読んで**、Task 6 の `frontend/src/lib/dbTls.ts` の `withDbTlsDefaults` の引数の型と、`dbTls.test.ts` の `withDbTlsDefaults({})` の呼び出しを、その型に合わせる(`mode` が必須なら、`{}` を渡すテストは `{ mode: "prefer" }` などに直す)。

- [ ] **Step 10: 整形してコミットする**

```bash
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src frontend/src/bindings/tauri.gen.ts docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md
git commit -m "feat(cache): DB接続のTLSモードとCAを設定・接続・コマンドに通す

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 3: sqlx のルートを OS のストアにする

**Files:**
- Modify: `src-tauri/Cargo.toml:88`(sqlx の feature とコメント)
- Modify: `CLAUDE.md`(`tls.rs` の段落の「`sqlx`(DB キャッシュ)は対象外で `webpki-roots` のまま」)

**Interfaces:**
- Consumes: なし。
- Produces: 検証系のモードが OS のストアの CA を信頼する(`import_root_certs` が `rustls-native-certs` になる)。

- [ ] **Step 1: 変更前の状態を記録する**

Run: `cd src-tauri && cargo tree -e features -i sqlx-core 2>&1 | grep -E "_tls-rustls|rustls-native-certs|webpki" | head`
Expected: `_tls-rustls-ring-webpki` が見える(変更前の確認)。

- [ ] **Step 2: feature を変える**

`src-tauri/Cargo.toml` の 88 行目を次にする(直前にコメントを足す)。

```toml
# DB キャッシュ(Issue #540)。TLS のルートは OS のストア(rustls-native-certs)。検証系のモードで、OS に入れた私的 CA を
# 信頼するため。sqlx は検証器を差し込む口を持たないので、#539 の rustls-platform-verifier は使えない。Android は
# OS のストアを読めず、設定の CA(PEM)だけが頼り(domain/db_tls.rs)。暗号プロバイダは ring のまま。
sqlx = { version = "0.9.0", default-features = false, features = ["mysql", "postgres", "runtime-tokio", "tls-rustls-ring-native-roots"] }
```

- [ ] **Step 3: ビルドと依存木を確かめる**

Run: `cd src-tauri && cargo check --lib 2>&1 | tail -5`
Expected: `Finished`(警告なし)。

Run: `cargo tree -e features -i sqlx-core 2>&1 | grep -E "_tls-rustls|native-certs|webpki"; echo ---; cargo tree -i rustls-native-certs 2>&1 | head -8; echo ---; cargo tree -i aws-lc-sys 2>&1 | head -3`
Expected: `_tls-rustls-ring-native-roots` と `rustls-native-certs`(dependents に `sqlx-core`)が見える。`webpki-roots` が `tokio-tungstenite` 側に残っていてよい。`aws-lc-sys` は「did not match any packages」(増えていない)。

- [ ] **Step 4: Android のビルドが通ることを確かめる**

`sqlx` の `ring` は Android でも `cc` が要るので、NDK の clang を渡す(CLAUDE.md の手順)。llama.cpp の C++ ビルドを避けるため `--no-default-features --features custom-protocol` を使う。メモリは `free -g` で空きとスワップを確かめてから流す。

```bash
NDK=$(ls -d ~/Android/Sdk/ndk/27.* | tail -1)
export ANDROID_NDK_ROOT=$NDK ANDROID_NDK_HOME=$NDK NDK_HOME=$NDK ANDROID_PLATFORM=android-26
BIN=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
export PATH=$BIN:$PATH CC_aarch64_linux_android=$BIN/aarch64-linux-android26-clang AR_aarch64_linux_android=$BIN/llvm-ar
cd src-tauri && cargo check --lib --target aarch64-linux-android --no-default-features --features custom-protocol 2>&1 | tail -5
```

Expected: `Finished`。失敗して原因が feature の変更なら止めて報告する(CLAUDE.md に従い、`cargo clean -p llama-cpp-sys-2` などの対処はこの変更と無関係なので足さない)。

- [ ] **Step 5: CLAUDE.md を更新する**

`CLAUDE.md` の `tls.rs` の段落にある「`sqlx`(DB キャッシュ)は対象外で `webpki-roots` のまま。」を、次に置き換える。

```
`sqlx`(DB キャッシュ)は `rustls-platform-verifier` を差し込む口が無いので別経路: feature は `tls-rustls-ring-native-roots` で、検証系のモード(`DbTlsMode::VerifyCa` / `VerifyFull`、Issue #540)のルートは OS のストア(`rustls-native-certs`)に、設定の `DbTls::ca_pem` を足したもの(Mozilla 同梱ルートの下限は無い)。`Prefer` / `Require` は証明書を検証しない。Android は `rustls-native-certs` が OS のストアを探せない(探索先が Termux のパスと `/etc/ssl/certs` だけ。ユーザー CA はアプリが直接読めない)ので、検証系のモードは `ca_pem` が必須(`DbTls::validated(true)`)。
```

- [ ] **Step 6: コミットする**

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock CLAUDE.md
git commit -m "build(deps): sqlxのTLSルートをOSのストアにする

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: Postgres の実 DB の TLS テスト

**Files:**
- Modify: `src-tauri/src/store/postgres_backend.rs`(`mod tests` に追加)

**Interfaces:**
- Consumes: Task 1 の `TestPki`、Task 2 の `PostgresConnectParams.tls`、`DbTls`、`DbTlsMode`。
- Produces: Postgres で、4 モードの成功と失敗が確かめられている。

方針: テスト用に、私的 CA が署名した証明書で TLS を有効にした Postgres を `GenericImage` で起動する。`with_copy_to` で入れたファイルは root 所有になり、Postgres は鍵ファイルの所有者とパーミッションを厳しく見るので、エントリポイントを `sh` にして、コピー・`chown postgres`・`chmod 600` をしてから `docker-entrypoint.sh` を実行する(この手順は docker で動くことを確認済み)。

- [ ] **Step 1: テストの補助を書く**

`src-tauri/src/store/postgres_backend.rs` の `mod tests` の末尾(最後の `}` の前)に追加する。

```rust
    // ---- TLS(Issue #540) ----

    use crate::domain::{DbTls, DbTlsMode};
    use crate::tls_testutil::TestPki;
    use testcontainers_modules::testcontainers::{
        core::{IntoContainerPort, WaitFor},
        GenericImage, ImageExt,
    };

    /// 私的 CA が署名した証明書で TLS を有効にした Postgres。drop でコンテナと匿名ボリュームを消す。
    struct TlsServer {
        _container: ContainerAsync<GenericImage>,
        port: u16,
    }

    async fn tls_server(pki: &TestPki) -> TlsServer {
        // コピーしたファイルは root 所有。Postgres は鍵の所有者とパーミッションを検査するので、
        // 起動前に postgres の所有・0600 にしてから公式のエントリポイントを実行する。
        let script = "cp /certs/server.crt /certs/server.key /var/lib/postgresql/ \
            && chown postgres /var/lib/postgresql/server.crt /var/lib/postgresql/server.key \
            && chmod 600 /var/lib/postgresql/server.key \
            && exec docker-entrypoint.sh postgres -c ssl=on \
               -c ssl_cert_file=/var/lib/postgresql/server.crt \
               -c ssl_key_file=/var/lib/postgresql/server.key";
        let container = GenericImage::new("postgres", "11-alpine")
            .with_exposed_port(5432.tcp())
            // 初期化用の一時サーバーは TCP を待ち受けないので、本番のサーバーだけが出す行を待つ。
            .with_wait_for(WaitFor::message_on_stderr("listening on IPv4 address"))
            .with_entrypoint("sh")
            .with_env_var("POSTGRES_PASSWORD", "postgres")
            .with_copy_to("/certs/server.crt", pki.server_cert_pem.clone().into_bytes())
            .with_copy_to("/certs/server.key", pki.server_key_pem.clone().into_bytes())
            .with_cmd(["-c", script])
            .start()
            .await
            .unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        TlsServer { _container: container, port }
    }

    fn tls_params(port: u16, tls: DbTls) -> PostgresConnectParams {
        PostgresConnectParams {
            host: "127.0.0.1".into(),
            port,
            database: "postgres".into(),
            user: "postgres".into(),
            password: "postgres".into(),
            tls,
        }
    }

    fn tls(mode: DbTlsMode, ca_pem: Option<&str>) -> DbTls {
        DbTls { mode, ca_pem: ca_pem.map(str::to_string) }
    }

    /// 接続が実際に TLS で暗号化されていること。
    async fn assert_encrypted(b: &PostgresBackend) {
        let ssl: bool = sqlx::query_scalar("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()")
            .fetch_one(b.pool())
            .await
            .unwrap();
        assert!(ssl, "the connection is not encrypted");
    }

    async fn assert_tls_error(params: PostgresConnectParams, what: &str) {
        match PostgresBackend::connect(&params).await {
            Ok(_) => panic!("{what}: connected, but it should have been rejected"),
            Err(e) => assert!(e.to_string().contains("TLS error:"), "{what}: {e}"),
        }
    }
```

- [ ] **Step 2: 私的 CA のサーバーで、4 モードの成否を確かめるテストを書く**

同じ `mod tests` に追加する。

```rust
    /// SAN に `127.0.0.1` を持つ証明書のサーバーに、各モードで繋ぐ。
    #[tokio::test]
    #[ignore]
    async fn tls_modes_against_a_private_ca_server() {
        let pki = TestPki::new(&["127.0.0.1"]);
        let server = tls_server(&pki).await;
        let port = server.port;

        // 検証しないモードは、私的 CA のサーバーにも繋がる。接続は暗号化される。
        for mode in [DbTlsMode::Prefer, DbTlsMode::Require] {
            let b = PostgresBackend::connect(&tls_params(port, tls(mode, None))).await.unwrap();
            assert_encrypted(&b).await;
        }

        // 正しい CA(PEM)を渡せば、検証系のモードが通る。
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            let b = PostgresBackend::connect(&tls_params(port, tls(mode, Some(&pki.ca_pem))))
                .await
                .unwrap();
            assert_encrypted(&b).await;
        }

        // CA を渡さない(OS のストアに無い)、または別の CA では、検証系のモードが拒否する。
        let other = TestPki::unrelated_ca_pem();
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            assert_tls_error(tls_params(port, tls(mode, None)), &format!("{mode:?} without a CA")).await;
            assert_tls_error(
                tls_params(port, tls(mode, Some(&other))),
                &format!("{mode:?} with another CA"),
            )
            .await;
        }
    }

    /// ホスト名(接続先 `127.0.0.1`)が証明書の SAN に無いとき、`VerifyFull` だけが拒否する。
    #[tokio::test]
    #[ignore]
    async fn verify_full_rejects_a_hostname_mismatch_but_verify_ca_accepts() {
        let pki = TestPki::new(&["db.example.test"]);
        let server = tls_server(&pki).await;
        let port = server.port;

        let b = PostgresBackend::connect(&tls_params(port, tls(DbTlsMode::VerifyCa, Some(&pki.ca_pem))))
            .await
            .unwrap();
        assert_encrypted(&b).await;

        assert_tls_error(
            tls_params(port, tls(DbTlsMode::VerifyFull, Some(&pki.ca_pem))),
            "VerifyFull with a mismatched hostname",
        )
        .await;
    }

    /// TLS を有効にしていない Postgres に、`Require` / 検証系は繋がらず、`Prefer` は従来どおり繋がる。
    #[tokio::test]
    #[ignore]
    async fn require_and_verify_fail_on_a_server_without_tls_but_prefer_connects() {
        let container = Postgres::default().start().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();

        PostgresBackend::connect(&tls_params(port, tls(DbTlsMode::Prefer, None)))
            .await
            .unwrap();
        for mode in [DbTlsMode::Require, DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            assert_tls_error(tls_params(port, tls(mode, None)), &format!("{mode:?} without server TLS")).await;
        }
    }
```

- [ ] **Step 3: OS のストアの CA を使うテストを書く**

環境変数 `SSL_CERT_FILE` を現在のプロセスで書き換えると、並列のテストと競合する(`set_var` は並行する `getenv` と競合しうる)。そこで、子プロセスとしてこのテストバイナリ自身を、`SSL_CERT_FILE` つきで起動する。子の側は、環境変数が無ければ何もせず成功する(普段の `--ignored` 実行を邪魔しない)。

```rust
    /// OS のストアに入れた私的 CA で、PEM を渡さなくても `VerifyFull` が通る(sqlx が OS のストアを読む)。
    /// `SSL_CERT_FILE` の書き換えは並列のテストと競合するので、環境変数つきの子プロセスで確かめる。
    #[tokio::test]
    #[ignore]
    async fn verify_full_trusts_a_ca_from_the_os_store() {
        let pki = TestPki::new(&["127.0.0.1"]);
        let server = tls_server(&pki).await;
        let ca_file = std::env::temp_dir().join(format!("tsumugi-os-ca-{}.pem", uuid::Uuid::new_v4()));
        std::fs::write(&ca_file, &pki.ca_pem).unwrap();

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "store::postgres_backend::tests::os_store_child",
                "--nocapture",
            ])
            .env("SSL_CERT_FILE", &ca_file)
            .env("TSUMUGI_TEST_PG_TLS_PORT", server.port.to_string())
            .status()
            .unwrap();
        std::fs::remove_file(&ca_file).ok();
        assert!(status.success(), "the child process failed: {status}");
    }

    /// `verify_full_trusts_a_ca_from_the_os_store` の子プロセス用。環境変数が無ければ何もしない。
    #[tokio::test]
    #[ignore]
    async fn os_store_child() {
        let Ok(port) = std::env::var("TSUMUGI_TEST_PG_TLS_PORT") else {
            return;
        };
        // PEM は渡さない。信頼の出所は `SSL_CERT_FILE` が指す OS のストアだけ。
        let b = PostgresBackend::connect(&tls_params(
            port.parse().unwrap(),
            tls(DbTlsMode::VerifyFull, None),
        ))
        .await
        .unwrap();
        assert_encrypted(&b).await;
    }
```

- [ ] **Step 4: 実行して通ることを確かめる**

`free -g` でメモリとスワップの空きを確かめてから流す。

1 つの `cargo test` に名前の違うフィルタは渡せないので、次の 4 回に分けて流す。

```bash
cd src-tauri
cargo test --lib postgres_backend::tests::tls_modes_against_a_private_ca_server -- --ignored --test-threads=2
cargo test --lib postgres_backend::tests::verify_full_rejects_a_hostname_mismatch_but_verify_ca_accepts -- --ignored --test-threads=2
cargo test --lib postgres_backend::tests::require_and_verify_fail_on_a_server_without_tls_but_prefer_connects -- --ignored --test-threads=2
cargo test --lib postgres_backend::tests::verify_full_trusts_a_ca_from_the_os_store -- --ignored --test-threads=2
```

Expected: すべて PASS。想定外の結果と対処:
- コンテナが起動しない / 待ち行を満たさない: `docker logs <id>` で、`private key file "…" has group or world access` なら `chmod 600` の行、`could not load` なら `chown` の行を確かめる。
- `Require` で、TLS 無しのサーバーが `TLS error:` にならない(sqlx が別のエラーを返す): 実際のエラーを `--nocapture` で見て、`Error::from_db_connect` の対象(`sqlx::Error::Tls` 以外)を確かめる。サーバーが TLS を拒否したときの sqlx のエラー型が `Configuration` なら、`from_db_connect` の `match` にその腕を足し(同じ `TLS error:` の印を付ける)、Task 2 の単体テストにその場合を足す。
- Postgres の `Require` で、環境変数 `PGSSLROOTCERT` が無い通常の状態でも私的 CA が通ることは、1 つ目のテストの `Require` で確認される(sqlx のコードどおり、検証しない)。

- [ ] **Step 5: コンテナの掃除を確かめる**

Run: `docker ps -a --format '{{.ID}} {{.Image}}' | grep -i postgres; docker volume ls -qf dangling=true | head`
Expected: テストのコンテナが残っていない(`TestBackend` と同様に、`ContainerAsync` の drop が消す)。残っていたら `docker rm -fv <id>`。

- [ ] **Step 6: 整形してコミットする**

```bash
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/store/postgres_backend.rs
git commit -m "test(cache): PostgresのTLSモードを実DBで確かめる

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 5: MySQL / MariaDB の実 DB の TLS テスト

**Files:**
- Modify: `src-tauri/src/store/mysql_backend.rs`(`mod tests` に追加)
- Modify: `CLAUDE.md`(Commands 節の MariaDB の説明に、TLS テストの 1 行)

**Interfaces:**
- Consumes: Task 1 の `TestPki`、Task 2 の `MySqlConnectParams.tls`。
- Produces: MySQL 8.1 と MariaDB で、4 モードの成功と失敗が確かめられている。

方針: `GenericImage` で、イメージ名とタグを環境変数 `TSUMUGI_TEST_MYSQL_TLS_IMAGE`(既定 `mysql:8.1`)から取る。MySQL と MariaDB は、どちらも `--ssl-ca` / `--ssl-cert` / `--ssl-key` を受け取り、起動の完了行に `port: 3306` を出す(初期化用の一時サーバーは `port: 0`)。MySQL 8.1 は TLS を既定で有効にするので、TLS 無しのサーバーは `--skip-ssl` で作る(MySQL 8.1 で動くことを確認済み)。

- [ ] **Step 1: テストの補助を書く**

`src-tauri/src/store/mysql_backend.rs` の `mod tests` の末尾に追加する。

```rust
    // ---- TLS(Issue #540) ----

    use crate::domain::{DbTls, DbTlsMode};
    use crate::tls_testutil::TestPki;
    use testcontainers_modules::testcontainers::{
        core::{IntoContainerPort, WaitFor},
        GenericImage, ImageExt,
    };

    struct TlsServer {
        _container: ContainerAsync<GenericImage>,
        port: u16,
    }

    /// `TSUMUGI_TEST_MYSQL_TLS_IMAGE`(`名前:タグ`。既定 `mysql:8.1`)のイメージで、TLS の設定を渡して起動する。
    /// `pki` が `None` のときは、TLS を無効にした(`--skip-ssl`)サーバー。MariaDB(`mariadb:11.4` など)でも同じ。
    async fn tls_server(pki: Option<&TestPki>) -> TlsServer {
        let image = std::env::var("TSUMUGI_TEST_MYSQL_TLS_IMAGE").unwrap_or_else(|_| "mysql:8.1".into());
        let (name, tag) = image.split_once(':').unwrap();
        let base = GenericImage::new(name, tag)
            .with_exposed_port(3306.tcp())
            // 初期化用の一時サーバーは `port: 0`。本番のサーバーだけが `port: 3306` を出す。
            .with_wait_for(WaitFor::message_on_stderr("port: 3306"))
            // root のパスワードなし(MySQL と MariaDB で環境変数の名前が違うので両方渡す)。
            .with_env_var("MYSQL_ALLOW_EMPTY_PASSWORD", "yes")
            .with_env_var("MARIADB_ALLOW_EMPTY_ROOT_PASSWORD", "1")
            // `mysql` はシステム用のスキーマ(`user` テーブルが別の形で既にある)なので、専用の DB `test` を作らせる。
            .with_env_var("MYSQL_DATABASE", "test")
            .with_env_var("MARIADB_DATABASE", "test");
        let container = match pki {
            Some(pki) => base
                .with_copy_to("/certs/ca.crt", pki.ca_pem.clone().into_bytes())
                .with_copy_to("/certs/server.crt", pki.server_cert_pem.clone().into_bytes())
                .with_copy_to("/certs/server.key", pki.server_key_pem.clone().into_bytes())
                .with_cmd([
                    "--ssl-ca=/certs/ca.crt",
                    "--ssl-cert=/certs/server.crt",
                    "--ssl-key=/certs/server.key",
                ])
                .start()
                .await
                .unwrap(),
            None => base.with_cmd(["--skip-ssl"]).start().await.unwrap(),
        };
        let port = container.get_host_port_ipv4(3306).await.unwrap();
        TlsServer { _container: container, port }
    }

    fn tls_params(port: u16, tls: DbTls) -> MySqlConnectParams {
        MySqlConnectParams {
            host: "127.0.0.1".into(),
            port,
            database: "test".into(),
            user: "root".into(),
            password: "".into(),
            tls,
        }
    }

    fn tls(mode: DbTlsMode, ca_pem: Option<&str>) -> DbTls {
        DbTls { mode, ca_pem: ca_pem.map(str::to_string) }
    }

    /// 接続が実際に TLS で暗号化されていること(`Ssl_cipher` が空でない)。
    async fn assert_encrypted(b: &MySqlBackend) {
        let (_, cipher): (String, String) = sqlx::query_as("SHOW SESSION STATUS LIKE 'Ssl_cipher'")
            .fetch_one(b.pool())
            .await
            .unwrap();
        assert!(!cipher.is_empty(), "the connection is not encrypted");
    }

    async fn assert_tls_error(params: MySqlConnectParams, what: &str) {
        match MySqlBackend::connect(&params).await {
            Ok(_) => panic!("{what}: connected, but it should have been rejected"),
            Err(e) => assert!(e.to_string().contains("TLS error:"), "{what}: {e}"),
        }
    }
```

- [ ] **Step 2: テストを書く**

```rust
    #[tokio::test]
    #[ignore]
    async fn tls_modes_against_a_private_ca_server() {
        let pki = TestPki::new(&["127.0.0.1"]);
        let server = tls_server(Some(&pki)).await;
        let port = server.port;

        for mode in [DbTlsMode::Prefer, DbTlsMode::Require] {
            let b = MySqlBackend::connect(&tls_params(port, tls(mode, None))).await.unwrap();
            assert_encrypted(&b).await;
        }

        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            let b = MySqlBackend::connect(&tls_params(port, tls(mode, Some(&pki.ca_pem))))
                .await
                .unwrap();
            assert_encrypted(&b).await;
        }

        let other = TestPki::unrelated_ca_pem();
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            assert_tls_error(tls_params(port, tls(mode, None)), &format!("{mode:?} without a CA")).await;
            assert_tls_error(
                tls_params(port, tls(mode, Some(&other))),
                &format!("{mode:?} with another CA"),
            )
            .await;
        }
    }

    /// ホスト名(接続先 `127.0.0.1`)が証明書の SAN に無いとき、`VerifyFull`(MySQL では VerifyIdentity)だけが拒否する。
    #[tokio::test]
    #[ignore]
    async fn verify_full_rejects_a_hostname_mismatch_but_verify_ca_accepts() {
        let pki = TestPki::new(&["db.example.test"]);
        let server = tls_server(Some(&pki)).await;
        let port = server.port;

        let b = MySqlBackend::connect(&tls_params(port, tls(DbTlsMode::VerifyCa, Some(&pki.ca_pem))))
            .await
            .unwrap();
        assert_encrypted(&b).await;

        assert_tls_error(
            tls_params(port, tls(DbTlsMode::VerifyFull, Some(&pki.ca_pem))),
            "VerifyFull with a mismatched hostname",
        )
        .await;
    }

    #[tokio::test]
    #[ignore]
    async fn require_and_verify_fail_on_a_server_without_tls_but_prefer_connects() {
        let server = tls_server(None).await;
        let port = server.port;

        MySqlBackend::connect(&tls_params(port, tls(DbTlsMode::Prefer, None)))
            .await
            .unwrap();
        for mode in [DbTlsMode::Require, DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            assert_tls_error(tls_params(port, tls(mode, None)), &format!("{mode:?} without server TLS")).await;
        }
    }
```

- [ ] **Step 3: MySQL 8.1 で実行する**

```bash
cd src-tauri
cargo test --lib mysql_backend::tests::tls_modes_against_a_private_ca_server -- --ignored --test-threads=2
cargo test --lib mysql_backend::tests::verify_full_rejects_a_hostname_mismatch_but_verify_ca_accepts -- --ignored --test-threads=2
cargo test --lib mysql_backend::tests::require_and_verify_fail_on_a_server_without_tls_but_prefer_connects -- --ignored --test-threads=2
```

Expected: すべて PASS。想定外の結果と対処:
- `tls_modes_against_a_private_ca_server` の `Require` が、MySQL 8.1 の自動生成の証明書ではなく指定した証明書で通ること(`assert_encrypted`)を確かめる。
- `MYSQL_ALLOW_EMPTY_PASSWORD` を渡した root で、ホスト `127.0.0.1` からの接続が拒否されるとき(MySQL は root を `%` に作る。通常は通る)は、`docker logs` を確かめる。
- `SHOW SESSION STATUS` の列の型が合わないとき(`query_as` が失敗する)は、`(String, String)` を `sqlx::Row` で 2 列目の文字列を読む形に直す。

- [ ] **Step 4: MariaDB でも実行する**

Run: `cd src-tauri && TSUMUGI_TEST_MYSQL_TLS_IMAGE=mariadb:11.4 cargo test --lib mysql_backend::tests::tls_modes_against_a_private_ca_server -- --ignored --test-threads=2`
Expected: PASS。続けて、残りの 2 つのテストも同じ環境変数で流す。MariaDB 11.4 が TLS を既定で要求する場合の挙動の違い(`--skip-ssl` で TLS 無しにできるか)で `require_and_verify_fail_on_a_server_without_tls_but_prefer_connects` だけ失敗するときは、その結果を記録して、テストに `if image.starts_with("mariadb")` の分岐を足さず、失敗の理由をコメントで残して MariaDB ではこの 1 件を対象外にする旨をユーザーに報告する(黙って落とさない)。

- [ ] **Step 5: コンテナの掃除を確かめる**

Run: `docker ps -a --format '{{.ID}} {{.Image}}' | grep -i "mysql\|maria"; docker volume ls -qf dangling=true`
Expected: テストのコンテナが残っていない。残っていたら `docker rm -fv <id>`。

- [ ] **Step 6: CLAUDE.md に実行方法を足す**

`CLAUDE.md` の Commands 節、MariaDB の説明(`# The same real-DB tests also run against MariaDB …` の段落)の直後に、次の行を足す。

```
# TLS のテスト(Issue #540)は、私的 CA で TLS を有効にしたコンテナを自分で起動する(`TSUMUGI_TEST_MYSQL_PORT` は見ない)。イメージは `TSUMUGI_TEST_MYSQL_TLS_IMAGE`(既定 `mysql:8.1`。MariaDB は `mariadb:11.4` など)で選ぶ: `cd src-tauri && TSUMUGI_TEST_MYSQL_TLS_IMAGE=mariadb:11.4 cargo test --lib mysql_backend::tests::tls_ -- --ignored --test-threads=2`
```

(テスト名が `tls_modes_against_a_private_ca_server` で `tls_` から始まるものだけが対象になるので、残りの 2 つは名前で指定する。)

- [ ] **Step 7: 整形してコミットする**

```bash
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/store/mysql_backend.rs CLAUDE.md
git commit -m "test(cache): MySQL/MariaDBのTLSモードを実DBで確かめる

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 6: 設定画面(フロントエンド)

**Files:**
- Create: `frontend/src/lib/dbTls.ts`
- Create: `frontend/src/lib/dbTls.test.ts`
- Modify: `frontend/src/ui/settings/CacheBackendSettings.svelte`
- Create: `frontend/src/ui/settings/CacheBackendSettings.test.ts`

**Interfaces:**
- Consumes: Task 2 が再生成した `bindings/tauri.gen.ts` の `DbTls`(`{ mode?: DbTlsMode; caPem?: string | null }`)、`DbTlsMode`、`CacheBackendConfig`(`Postgres` / `MySql` に `tls?: DbTls`)。
- Produces: `DB_TLS_MODES`、`withDbTlsDefaults(tls)`、`isVerifyMode(mode)`、`isTlsError(message)`。

- [ ] **Step 1: 失敗するテストを書く(ロジック)**

`frontend/src/lib/dbTls.test.ts`:

```ts
import { describe, expect, it } from "vitest";
import { DB_TLS_MODES, isTlsError, isVerifyMode, withDbTlsDefaults } from "./dbTls";

describe("withDbTlsDefaults", () => {
  it("tls が無い・空なら、検証なし(prefer)+ CA なし", () => {
    expect(withDbTlsDefaults(undefined)).toEqual({ mode: "prefer", caPem: "" });
    expect(withDbTlsDefaults({})).toEqual({ mode: "prefer", caPem: "" });
    expect(withDbTlsDefaults({ mode: "require", caPem: null })).toEqual({ mode: "require", caPem: "" });
  });

  it("指定された値はそのまま使う", () => {
    expect(withDbTlsDefaults({ mode: "verifyFull", caPem: "PEM" })).toEqual({
      mode: "verifyFull",
      caPem: "PEM",
    });
  });
});

describe("isVerifyMode", () => {
  it("検証系の 2 つだけ true", () => {
    expect(isVerifyMode("prefer")).toBe(false);
    expect(isVerifyMode("require")).toBe(false);
    expect(isVerifyMode("verifyCa")).toBe(true);
    expect(isVerifyMode("verifyFull")).toBe(true);
  });
});

describe("isTlsError", () => {
  it("Rust が付ける印 `TLS error:` を含むときだけ true", () => {
    expect(isTlsError("failed to connect to Postgres: db error: TLS error: bad certificate")).toBe(true);
    expect(isTlsError("failed to connect to Postgres: db error: database error: pool timed out")).toBe(false);
    expect(isTlsError("")).toBe(false);
  });
});

describe("DB_TLS_MODES", () => {
  it("4 つのモードが、既定(prefer)を先頭にして並ぶ", () => {
    expect(DB_TLS_MODES.map((m) => m.value)).toEqual(["prefer", "require", "verifyCa", "verifyFull"]);
    for (const m of DB_TLS_MODES) {
      expect(m.label.length).toBeGreaterThan(0);
      expect(m.description.length).toBeGreaterThan(0);
    }
  });
});
```

- [ ] **Step 2: 失敗することを確かめる**

Run: `cd frontend && npx vitest run src/lib/dbTls.test.ts 2>&1 | tail -10`
Expected: FAIL(`./dbTls` が無い)。

- [ ] **Step 3: ロジックを書く**

`frontend/src/lib/dbTls.ts`:

```ts
// キャッシュ DB(Postgres / MySQL)の TLS 設定(Issue #540)。
// Rust 側の `#[serde(default)]` のフィールドは、生成される TS では省略可能になる。欠けた項目は、
// ここで既定値(検証なし + CA なし)を補ってから使う(`speechDefaults.ts` と同じ作法)。
import type { DbTls, DbTlsMode } from "../bindings/tauri.gen";

export interface DbTlsValue {
  mode: DbTlsMode;
  /** 入力欄の値。未設定は空文字。 */
  caPem: string;
}

export const DB_TLS_MODES: { value: DbTlsMode; label: string; description: string }[] = [
  {
    value: "prefer",
    label: "検証なし(既定)",
    description: "TLS が使えれば使います。証明書は確認しません。LAN 内の DB 向けです。",
  },
  {
    value: "require",
    label: "TLS 必須(検証なし)",
    description:
      "TLS が使えなければ接続しません。証明書は確認しません。盗聴は防げますが、中間者攻撃は防げません。",
  },
  {
    value: "verifyCa",
    label: "証明書を検証",
    description: "証明書が信頼できる CA のものか確認します。ホスト名は確認しません。",
  },
  {
    value: "verifyFull",
    label: "証明書とホスト名を検証",
    description: "証明書と、接続先のホスト名が合っているか確認します。LAN の外の DB にはこれを推奨します。",
  },
];

export function withDbTlsDefaults(tls: DbTls | undefined): DbTlsValue {
  return { mode: tls?.mode ?? "prefer", caPem: tls?.caPem ?? "" };
}

/** サーバー証明書を検証するモードか(Rust の `DbTlsMode::verifies` と揃える)。 */
export function isVerifyMode(mode: DbTlsMode): boolean {
  return mode === "verifyCa" || mode === "verifyFull";
}

/** 接続エラーが TLS の失敗か。Rust が `TLS error:` を文面に含める(`Error::from_db_connect`)。 */
export function isTlsError(message: string): boolean {
  return message.includes("TLS error:");
}
```

- [ ] **Step 4: ロジックのテストが通ることを確かめる**

Run: `cd frontend && npx vitest run src/lib/dbTls.test.ts 2>&1 | tail -10`
Expected: PASS。

- [ ] **Step 5: 失敗するテストを書く(コンポーネント)**

`frontend/src/ui/settings/CacheBackendSettings.test.ts`:

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { commands } from "../../bindings/tauri.gen";
import type { CacheBackendConfig } from "../../bindings/tauri.gen";

// platform.ts は import 時に plugin-os の platform() を呼ぶので、`uiScale.test.ts` と同じ作法で、
// isMobilePlatform を差し替え可能にしてスタブする。
const platformMock = vi.hoisted(() => ({ isMobilePlatform: false }));
vi.mock("../../lib/platform", () => platformMock);
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const { default: CacheBackendSettings } = await import("./CacheBackendSettings.svelte");

const ok = <T,>(data: T) => ({ status: "ok" as const, data });

function load(config: CacheBackendConfig) {
  vi.spyOn(commands, "getCacheBackend").mockResolvedValue(ok(config));
}

beforeEach(() => {
  platformMock.isMobilePlatform = false;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("CacheBackendSettings の TLS", () => {
  it("SQLite のときは TLS の選択を出さない", async () => {
    load({ type: "sqlite" });
    const { findByText, queryByTestId } = render(CacheBackendSettings);
    await findByText("SQLite(ローカル、既定)");
    expect(queryByTestId("db-tls-mode-prefer")).toBeNull();
  });

  it("tls を持たない既存の設定は「検証なし」を選んだ状態で、PEM 欄は出ない", async () => {
    load({ type: "postgres", host: "db", port: 5432, database: "t", user: "u" });
    const { findByTestId, queryByTestId } = render(CacheBackendSettings);
    const prefer = (await findByTestId("db-tls-mode-prefer")) as HTMLInputElement;
    expect(prefer.checked).toBe(true);
    expect(queryByTestId("db-tls-ca-pem")).toBeNull();
  });

  it("検証系を選ぶと PEM 欄が出て、保存すると tls が渡る", async () => {
    load({ type: "postgres", host: "db", port: 5432, database: "t", user: "u" });
    const set = vi.spyOn(commands, "setCacheBackend").mockResolvedValue(ok(null));
    const { findByTestId, getByRole, getByLabelText } = render(CacheBackendSettings);

    await fireEvent.click(await findByTestId("db-tls-mode-verifyFull"));
    const pem = (await findByTestId("db-tls-ca-pem")) as HTMLTextAreaElement;
    await fireEvent.input(pem, { target: { value: "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----" } });
    await fireEvent.input(getByLabelText("パスワード"), { target: { value: "pw" } });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));

    await vi.waitFor(() => expect(set).toHaveBeenCalledTimes(1));
    expect(set).toHaveBeenCalledWith(
      {
        type: "postgres",
        host: "db",
        port: 5432,
        database: "t",
        user: "u",
        tls: {
          mode: "verifyFull",
          caPem: "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
        },
      },
      "pw",
    );
  });

  it("検証なし・TLS 必須のときは、入力済みの PEM があっても caPem を渡さない", async () => {
    load({
      type: "mySql",
      host: "db",
      port: 3306,
      database: "t",
      user: "u",
      tls: { mode: "verifyCa", caPem: "OLD-PEM" },
    });
    const set = vi.spyOn(commands, "setCacheBackend").mockResolvedValue(ok(null));
    const { findByTestId, getByRole, getByLabelText } = render(CacheBackendSettings);

    const pem = (await findByTestId("db-tls-ca-pem")) as HTMLTextAreaElement;
    expect(pem.value).toBe("OLD-PEM");
    await fireEvent.click(await findByTestId("db-tls-mode-require"));
    await fireEvent.input(getByLabelText("パスワード"), { target: { value: "pw" } });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));

    await vi.waitFor(() => expect(set).toHaveBeenCalledTimes(1));
    expect(set.mock.calls[0][0]).toMatchObject({ type: "mySql", tls: { mode: "require", caPem: null } });
  });

  it("TLS の失敗は「TLS の検証に失敗しました」、それ以外は「接続に失敗しました」と出す", async () => {
    load({ type: "postgres", host: "db", port: 5432, database: "t", user: "u" });
    const set = vi.spyOn(commands, "setCacheBackend");
    const { findByTestId, getByRole, findByRole } = render(CacheBackendSettings);
    await findByTestId("db-tls-mode-prefer");

    set.mockResolvedValueOnce({
      status: "error",
      error: "failed to connect to Postgres: db error: TLS error: bad certificate",
    });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));
    expect((await findByRole("alert")).textContent).toContain("TLS の検証に失敗しました");

    set.mockResolvedValueOnce({
      status: "error",
      error: "failed to connect to Postgres: db error: database error: pool timed out",
    });
    await fireEvent.click(getByRole("button", { name: "保存して切り替え" }));
    await vi.waitFor(async () =>
      expect((await findByRole("alert")).textContent).toContain("接続に失敗しました"),
    );
  });

  it("スマホでは、検証系のモードで PEM が空だと保存できず、理由を出す", async () => {
    platformMock.isMobilePlatform = true;
    load({
      type: "postgres",
      host: "db",
      port: 5432,
      database: "t",
      user: "u",
      tls: { mode: "verifyFull", caPem: null },
    });
    const { findByTestId, getByRole } = render(CacheBackendSettings);
    const hint = await findByTestId("db-tls-android-hint");
    expect(hint.textContent).toContain("OS の CA を使えません");
    expect((getByRole("button", { name: "保存して切り替え" }) as HTMLButtonElement).disabled).toBe(true);

    await fireEvent.input(await findByTestId("db-tls-ca-pem"), {
      target: { value: "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----" },
    });
    expect((getByRole("button", { name: "保存して切り替え" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("ファイルから読み込むと、PEM 欄にその内容が入る", async () => {
    load({
      type: "postgres",
      host: "db",
      port: 5432,
      database: "t",
      user: "u",
      tls: { mode: "verifyCa", caPem: null },
    });
    const { findByTestId } = render(CacheBackendSettings);
    const input = (await findByTestId("db-tls-ca-file")) as HTMLInputElement;
    const file = new File(["-----BEGIN CERTIFICATE-----\nBBBB\n-----END CERTIFICATE-----"], "ca.pem", {
      type: "application/x-pem-file",
    });
    await fireEvent.change(input, { target: { files: [file] } });
    await vi.waitFor(async () => {
      const pem = (await findByTestId("db-tls-ca-pem")) as HTMLTextAreaElement;
      expect(pem.value).toContain("BBBB");
    });
  });
});
```

- [ ] **Step 6: 失敗することを確かめる**

Run: `cd frontend && npx vitest run src/ui/settings/CacheBackendSettings.test.ts 2>&1 | tail -20`
Expected: FAIL(`db-tls-mode-*` が無い)。

- [ ] **Step 7: コンポーネントを実装する**

`frontend/src/ui/settings/CacheBackendSettings.svelte` の `<script>` を次のように変える(既存の変数・関数は残し、追加・変更する部分だけを示す)。

```ts
  import { commands } from "../../bindings/tauri.gen";
  import type { CacheBackendConfig, DbTlsMode } from "../../bindings/tauri.gen";
  import { Button } from "$lib/components/ui/button";
  import { isMobilePlatform } from "../../lib/platform";
  import { DB_TLS_MODES, isTlsError, isVerifyMode, withDbTlsDefaults } from "../../lib/dbTls";

  let mode = $state<CacheBackendConfig["type"]>("sqlite");
  let host = $state("");
  let port = $state(5432);
  let database = $state("");
  let user = $state("");
  let password = $state("");
  let tlsMode = $state<DbTlsMode>("prefer");
  let caPem = $state("");
  let loading = $state(true);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);

  // Android(スマホ)は sqlx が OS の CA を読めないので、検証系のモードは PEM が必須(Rust も弾く)。
  const needsCa = $derived(
    isMobilePlatform && (mode === "postgres" || mode === "mySql") && isVerifyMode(tlsMode),
  );
  const missingCa = $derived(needsCa && caPem.trim() === "");
```

`$effect` の読み込みに、`tls` の反映を足す。

```ts
      if (r.data.type === "postgres" || r.data.type === "mySql") {
        host = r.data.host;
        port = r.data.port;
        database = r.data.database;
        user = r.data.user;
        const t = withDbTlsDefaults(r.data.tls);
        tlsMode = t.mode;
        caPem = t.caPem;
      }
```

`save()` の `config` の組み立てを次にする。

```ts
      let config: CacheBackendConfig;
      // 検証系のモードのときだけ CA を渡す(他のモードでは使わないので、入力欄に残っていても送らない)。
      const tls = {
        mode: tlsMode,
        caPem: isVerifyMode(tlsMode) && caPem.trim() !== "" ? caPem : null,
      };
      if (mode === "sqlite") {
        config = { type: "sqlite" };
      } else if (mode === "postgres") {
        config = { type: "postgres", host, port, database, user, tls };
      } else {
        config = { type: "mySql", host, port, database, user, tls };
      }
```

PEM をファイルから読む関数を足す。

```ts
  // PEM をファイルから読み込む(ペーストの代わり。デスクトップ向け)。
  async function loadCaFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    try {
      caPem = await file.text();
    } catch (error) {
      err = String(error);
    } finally {
      input.value = "";
    }
  }
```

テンプレートの、パスワードの `</label>` の直後(`</div>` の前)に、TLS の選択を足す。

```svelte
      <fieldset class="mt-1 flex flex-col gap-1.5 border-0 p-0">
        <legend class="mb-1 p-0 text-sm text-muted-foreground">TLS</legend>
        {#each DB_TLS_MODES as m (m.value)}
          <label class="flex items-start gap-2 text-sm">
            <input
              class="mt-1"
              type="radio"
              name="db-tls-mode"
              value={m.value}
              bind:group={tlsMode}
              data-testid={`db-tls-mode-${m.value}`}
            />
            <span class="flex flex-col">
              <span>{m.label}</span>
              <span class="text-xs text-muted-foreground">{m.description}</span>
            </span>
          </label>
        {/each}
      </fieldset>
      {#if isVerifyMode(tlsMode)}
        <label class="flex flex-col gap-1 text-sm">
          <span class="text-muted-foreground">CA 証明書(PEM)</span>
          <textarea
            class="resize-y rounded-lg border border-border bg-muted px-2.5 py-2 font-mono text-xs text-foreground"
            rows="5"
            placeholder={"-----BEGIN CERTIFICATE-----\n…\n-----END CERTIFICATE-----"}
            bind:value={caPem}
            data-testid="db-tls-ca-pem"
          ></textarea>
          <input
            class="text-xs"
            type="file"
            accept=".pem,.crt,.cer"
            onchange={loadCaFile}
            data-testid="db-tls-ca-file"
          />
          <span class="text-xs text-muted-foreground">
            OS のストアにある CA に加えて信頼します。私的 CA を OS に入れていない場合に使います。
          </span>
          {#if needsCa}
            <span class="text-xs text-destructive" data-testid="db-tls-android-hint">
              Android では OS の CA を使えません。CA 証明書(PEM)を入力してください。
            </span>
          {/if}
        </label>
      {/if}
```

保存ボタンとエラー表示を次にする。

```svelte
  <Button type="button" disabled={busy || loading || missingCa} onclick={save}>{busy ? "接続確認中…" : "保存して切り替え"}</Button>
...
{#if err}<p class="mt-2 mb-0 text-sm text-destructive" role="alert">{isTlsError(err) ? "TLS の検証に失敗しました" : "接続に失敗しました"}: {err}</p>{/if}
```

(パスワードの `<label>` は `getByLabelText("パスワード")` で引けるよう、既存の `<span>パスワード</span>` を内包した構造のまま変えない。)

- [ ] **Step 8: テストと型・lint が通ることを確かめる**

Run: `cd frontend && npx vitest run src/ui/settings/CacheBackendSettings.test.ts src/lib/dbTls.test.ts 2>&1 | tail -20`
Expected: すべて PASS。WebKitGTK / Android WebView での `<input type="file">` の動作は、jsdom のテストでは確かめられない。Task 7 の最後に実機で確認する。

Run: `cd frontend && pnpm check 2>&1 | tail -10 && pnpm lint 2>&1 | tail -10 && pnpm test 2>&1 | tail -8`
Expected: 型・lint・全テストが通る。

- [ ] **Step 9: コミットする**

```bash
git add frontend/src/lib/dbTls.ts frontend/src/lib/dbTls.test.ts frontend/src/ui/settings/CacheBackendSettings.svelte frontend/src/ui/settings/CacheBackendSettings.test.ts
git commit -m "feat(ui): キャッシュDBのTLSモードとCA(PEM)を設定画面で選べるようにする

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 7: ドキュメントと最終確認

**Files:**
- Modify: `docs/guide/user-guide.md`(「データ」設定の説明、321-322 行付近)
- Modify: `docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md`(「計画の最初に確認すること」の結果)

**Interfaces:**
- Consumes: Task 1〜6 の成果。

- [ ] **Step 1: ユーザーガイドを更新する**

`docs/guide/user-guide.md` の「データ」設定の段落(「PostgreSQL/MySQL利用時はユーザー自身が用意した稼働中のインスタンス…」)の直後、「対応バージョン」の箇条書きの前に、次の箇条書きを足す。

```
  - TLS: 「TLS」で接続の暗号化と証明書の確認を選べます。「検証なし(既定)」は、TLSが使えれば使い、証明書は確認しません(LAN内のDB向け)。「TLS必須(検証なし)」は、TLSが使えなければ接続しませんが、証明書は確認しません。「証明書を検証」は、証明書が信頼できるCAのものか確認します。「証明書とホスト名を検証」は、さらに接続先のホスト名が証明書と合っているか確認します。LANの外のDBには後者を推奨します。検証するモードでは、OS(Linux・macOS・Windows)に入れたCAを信頼します。私的CAをOSに入れていない場合は、「CA証明書(PEM)」にCAを貼り付けるか、ファイルから読み込みます(OSのCAに加えて信頼されます)。Androidでは、DBへの接続でOSのCAを使えないため、検証するモードではCA証明書(PEM)の入力が必須です。証明書の確認に失敗したときは、「TLSの検証に失敗しました」と表示され、切替前のバックエンドのまま維持されます。
```

- [ ] **Step 2: spec に確認結果を残す**

`docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md` の「計画の最初に確認すること」を、結果の記録に書き換える。

```markdown
## 計画の最初に確認したこと(結果)

- `webpki-roots` は `tokio-tungstenite` が引くので依存木に残る。sqlx のルート選択は、`rustls-native-certs` の feature があれば `import_root_certs` がそちらになるので、sqlx 側は OS のストアだけになる(`aws-lc-sys` は増えない)。
- `PgConnectOptions::new()` は `PGSSLROOTCERT` / `PGSSLMODE` などの環境変数を読み、API で打ち消せない(`ssl_root_cert` は `pub(crate)`)。`Prefer` / `Require` は sqlx のコード上、証明書を検証しないので CA は使われない。検証系のモードで、ユーザー自身が設定した `PGSSLROOTCERT` が信頼に足されるのは Postgres の標準の挙動であり、打ち消さない(`PostgresBackend::connect` のコメントに残した)。
- `rcgen` 0.14.10(`ring` のみ)で、CA とサーバー証明書をテストの中で作れる。`aws-lc-sys` は増えない。
- Postgres のコンテナは、エントリポイントを `sh` にして、証明書のコピー・`chown postgres`・`chmod 600` をしてから `docker-entrypoint.sh` を実行する(`with_copy_to` は root 所有で、Postgres が鍵の所有者を検査するため)。MySQL / MariaDB は `--ssl-ca` / `--ssl-cert` / `--ssl-key` を渡すだけで足りる。TLS 無しは `--skip-ssl`。
- `<input type="file">` は、jsdom のテストでは動作を確かめられない。実機(WebKitGTK、Android の WebView)の確認は、最終確認で行う。
- Android でユーザー CA が直接読めないことは、AOSP の仕様としての理解のまま、この機種では未確認。
```

- [ ] **Step 3: 全体のテスト・整形・clippy**

```bash
cd src-tauri
cargo +stable fmt --all -- --check
cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings 2>&1 | tail -15
cargo test --lib 2>&1 | tail -15
```

Expected: 整形の差分なし、clippy の指摘なし、テスト全体 PASS。clippy が `rcgen` のテスト補助や新しい関数に指摘を出したら、その場で直す。

```bash
cd ../frontend && pnpm check && pnpm lint && pnpm test 2>&1 | tail -8
```

Expected: すべて通る。

- [ ] **Step 4: 実 DB のテストを通しで流す**

メモリとスワップを確かめてから流す。

```bash
free -g | head -3
cd src-tauri
cargo test --lib postgres_ -- --ignored --test-threads=2 2>&1 | tail -15
cargo test --lib mysql_ -- --ignored --test-threads=2 2>&1 | tail -15
```

Expected: 既存の実 DB のテストと、Task 4・5 の TLS のテストがすべて PASS(既存のテストは `tls: Default::default()` = `Prefer` で、従来どおり動く)。終わったら `docker ps -a` と `docker volume ls -f dangling=true` で、テストのコンテナと匿名ボリュームが残っていないことを確かめる。

- [ ] **Step 5: 実際の画面で確かめる**

CLAUDE.md の規則に従い、実 UI の確認は Xvfb 越し(`WAYLAND_DISPLAY` も unset)で行い、ユーザーの実画面に出さない。手順は memory の `reference-real-screen-check-via-e2e-compose` / `feedback-dev-server-verification-must-use-virtual-display` に従う。確認すること:

1. 設定 → データ → ノートキャッシュのバックエンドで、PostgreSQL を選ぶと TLS の 4 つの選択が出る。既定は「検証なし」。
2. 「証明書を検証」「証明書とホスト名を検証」を選ぶと、PEM 欄と「ファイルから読み込む」が出る。ファイルを選ぶと PEM 欄に入る(WebKitGTK の `<input type="file">` が動くこと)。
3. Task 4 と同じ手順で TLS を有効にした Postgres を起動し(私的 CA)、「証明書とホスト名を検証」+ PEM で「保存して切り替え」が成功し、CA なしでは「TLS の検証に失敗しました」と表示される。
4. 後片付け: 起動した `cargo tauri dev`、Xvfb、テスト用のコンテナを、自分で起動した PID・ID を指定して止める(`pkill` / `killall` は使わない)。

確認できなかった項目(Android の WebView でのファイル選択、Android で PEM なしの検証系が即座にエラーになること、実機のユーザー CA)は、確認していないと明記してユーザーに報告する。

- [ ] **Step 6: コミットしてブランチを確認する**

```bash
git add docs/guide/user-guide.md docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md
git commit -m "docs(cache): DBのTLSモードをユーザーガイドとspecに反映する

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
git log --oneline origin/main..HEAD
```

Expected: spec、Task 1〜7 のコミットが並ぶ。push と PR(`Fixes #540`)は、ユーザーの指示を待ってから行う(`gh pr create` の本文は `.github/pull_request_template.md` の構成に手で合わせる)。
