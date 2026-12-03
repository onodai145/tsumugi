# Android で DB キャッシュの検証系 TLS モードに OS の CA を使う(Issue #741)Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Android でも、検証系の TLS モード(`VerifyCa` / `VerifyFull`)で OS の CA(システム CA とユーザー CA)を信頼し、PEM を「OS の CA に加えて信頼する」任意入力に戻す。

**Architecture:** 新しい `os_ca.rs` が、Android では Rust から JNI で `java.security.KeyStore("AndroidCAStore")` を呼んで OS の CA を取り出し(Kotlin の変更なし)、設定の CA(PEM)と連結して、sqlx の `ssl_root_cert_from_pem` / `ssl_ca_from_pem` に渡す。取り出しに失敗しても検証は省かない(ルートが足りなければ従来どおり接続が失敗する)。`DbTls::validated` の「Android で PEM 必須」と、UI のスマホ用の保存停止は外す。

**Tech Stack:** Rust(`jni` 0.22、`ndk_context`、`sqlx` 0.9、`tokio::task::spawn_blocking`)、Svelte 5 + Vitest。

**Spec:** `docs/superpowers/specs/2026-12-03-issue-741-android-os-ca-design.md`

## Global Constraints

- デスクトップの挙動は変わらない。`os_ca_pem()` は Android 以外で `None` で、sqlx に渡す PEM は従来と同じ(設定の CA だけ)。
- `Prefer` / `Require` は証明書を検証しないので、OS の CA を取り出さず、何も渡さない。
- OS の CA を取り出せなかったとき(JNI の初期化前、例外、alias が 0 件など)は、`log::warn!` を出して `None` にし、**検証を省かない**(平文にも検証なしにも落ちない)。ルートは設定の CA だけになり、足りなければ接続が失敗する。
- JNI のローカル参照は、alias ごとに `with_local_frame` で解放する(既定の上限 512 を、130 件超の alias で超えるため)。Java の例外は、そのたびに確認して `exception_clear` する。
- JNI の呼び出しは、`connect()`(`async`)の中で `tokio::task::spawn_blocking` に入れる。
- `DbTls::validated` は `android` 引数を持たない(`validated(self)`)。`CacheBackendConfig::with_validated_tls(self)` も同じ。PEM の検証(証明書として 1 件以上読める、秘密鍵や証明書以外は残さない)は変えない。
- 設定の保存形式は変えない(古い設定 JSON は影響を受けない)。
- コミットメッセージは件名 1 行だけ(本文なし)。Conventional Commits 形式。末尾に `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>` を付ける。`--no-verify` は使わない。コミットが失敗したら止めて報告する(リトライしない)。
- `cd src-tauri && cargo +stable fmt --all` をコミット前に実行する。`cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings` は push の前に通す。
- Android の確認は、ビルド(APK・Gradle)とエミュレーター・Docker を**同時に動かさない**(過去に 3 回 OOM でデスクトップごと落ちた)。エミュレーターは `systemd-run --user --scope -p MemoryHigh=5500M -p MemoryMax=6G -p MemorySwapMax=0` で、`-memory 2048` を付けて起動し、`adb` は必ず `-s emulator-5570`(`adb devices` にはユーザーの実機スマホが出ていることがある。触らない)。プロセスは `pkill` / `killall` を使わず、正確な PID かコンテナ ID で止める。
- ブランチは `feat/issue-741-android-os-ca`(作成済み)。`main` には直接コミットしない。

## Review Focus

- デスクトップで、検証系のモードに渡る PEM が従来と同じ(設定の CA だけ)で、OS の CA を取り出す呼び出しを増やさない(Task 1)。
- `Prefer` / `Require` では、設定に CA(PEM)があっても何も渡らず、OS の CA も取り出さない(Task 1)。
- OS の CA を取り出せなかったとき、検証が省かれず、ルートは設定の CA だけになる(Task 1、Task 2 のエミュレーターでの確認)。
- Android の CA が 130 件を超えても、ローカル参照の上限で落ちない(Task 2、Task 5 のエミュレーターでの確認)。
- Android(スマホ)でも、検証系のモードで PEM が空のまま保存でき、ヒントが出ない(Task 3、Task 4)。

---

## File Structure

| ファイル | 役割 |
|---|---|
| `src-tauri/src/os_ca.rs`(新規) | OS の CA の取り出し(Android は JNI)、設定の CA との連結、`root_pem_for_connect` |
| `src-tauri/src/domain/db_tls.rs` | DER → PEM(`der_to_pem`)を `pub(crate)` にする。`validated` から `android` 引数を外す |
| `src-tauri/src/domain/cache_backend.rs`、`src-tauri/src/commands/cache_backend.rs` | `with_validated_tls` の引数を外す |
| `src-tauri/src/store/postgres_backend.rs` / `mysql_backend.rs` | `ca_pem_for_connect()` の代わりに `root_pem_for_connect()` を使う |
| `frontend/src/ui/settings/CacheBackendSettings.svelte` | スマホ用の保存停止とヒントを外す |
| `docs/guide/user-guide.md`、`CLAUDE.md`、#540 の spec | 記述の更新 |

---

### Task 1: `os_ca.rs`(連結・`root_pem_for_connect`)と、両バックエンドへの接続

**Files:**
- Create: `src-tauri/src/os_ca.rs`
- Modify: `src-tauri/src/lib.rs`(`mod os_ca;`)
- Modify: `src-tauri/src/domain/db_tls.rs`(`encode_certificates` を `der_to_pem` にして `pub(crate)` に)
- Modify: `src-tauri/src/store/postgres_backend.rs`、`src-tauri/src/store/mysql_backend.rs`(`connect`)

**Interfaces:**
- Produces:
  - `domain::db_tls::der_to_pem(ders: &[impl AsRef<[u8]>]) -> String`(`pub(crate)`。各証明書を `CERTIFICATE` の PEM(64 文字折り返し、LF)にして、空行なしで連結)
  - `os_ca::merge_root_pems(os: Option<String>, user: Option<&str>) -> Option<String>`(`pub(crate)`)
  - `os_ca::root_pem_for_connect(tls: &DbTls) -> Option<String>`(`pub(crate) async`)
  - `os_ca::os_ca_pem() -> Option<String>`(Android 以外は `None`。Android の中身は Task 2)

この Task は、デスクトップでの確認だけを行う。Android 向けの中身(`mod android`)は Task 2 で足すので、この Task のコミットの時点では Android のビルドは通らない(Task 2 で通す)。

- [ ] **Step 1: 失敗するテストを書く(`der_to_pem`)**

`src-tauri/src/domain/db_tls.rs` の `mod tests` の末尾(最後の `}` の前)に追加する。

```rust
    /// DER を PEM に直して読み直すと、同じ証明書が読める。複数件も、空行なしで連結される。
    #[test]
    fn der_to_pem_roundtrips_one_and_several_certificates() {
        let a = pem();
        let b = TestPki::unrelated_ca_pem();
        let read = |pem: &str| -> Vec<CertificateDer<'static>> {
            CertificateDer::pem_slice_iter(pem.as_bytes())
                .collect::<std::result::Result<_, _>>()
                .unwrap()
        };
        let ders: Vec<CertificateDer<'static>> = [read(&a), read(&b)].concat();

        let one = der_to_pem(&ders[..1]);
        assert_eq!(read(&one), ders[..1].to_vec());
        assert!(one.starts_with("-----BEGIN CERTIFICATE-----\n"));
        assert!(one.ends_with("-----END CERTIFICATE-----"));

        let two = der_to_pem(&ders);
        assert_eq!(read(&two), ders);
        assert!(!two.contains("\n\n"), "blank line in {two:?}");

        // 生のバイト列(`Vec<u8>`)も受け取れる(Android の JNI は `Vec<u8>` で返す)。
        let raw: Vec<Vec<u8>> = ders.iter().map(|d| d.as_ref().to_vec()).collect();
        assert_eq!(der_to_pem(&raw), two);
    }
```

- [ ] **Step 2: 失敗することを確かめる**

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib db_tls 2>&1 | grep -E "^error" | sort | uniq -c`
Expected: `cannot find function 'der_to_pem'` のコンパイルエラー。

- [ ] **Step 3: `der_to_pem` を実装する**

`src-tauri/src/domain/db_tls.rs` の `encode_certificates` を、次に置き換える(関数名、シグネチャ、可視性を変える)。`validate_ca_pem` の呼び出し(`encode_certificates(&certs)`)も `der_to_pem(&certs)` に直す。

```rust
/// 証明書(DER)を、PEM(`CERTIFICATE`、64 文字で折り返し、LF)に直して、空行なしで連結する。
/// 設定の CA(PEM)の正規化と、Android の OS の CA(JNI で取り出した DER)の両方で使う。
pub(crate) fn der_to_pem(ders: &[impl AsRef<[u8]>]) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    ders.iter()
        .map(|der| {
            let b64 = STANDARD.encode(der.as_ref());
            let body = b64
                .as_bytes()
                .chunks(64)
                .map(|line| std::str::from_utf8(line).expect("base64 is ASCII"))
                .collect::<Vec<_>>()
                .join("\n");
            format!("-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----")
        })
        .collect::<Vec<_>>()
        .join("\n")
}
```

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib db_tls 2>&1 | grep -E "^error|panicked|test result"`
Expected: `test result: ok. 12 passed`(既存の 11 件 + 新しい 1 件)。

- [ ] **Step 4: 失敗するテストを書く(`os_ca.rs`)**

`src-tauri/src/os_ca.rs` を、テストモジュールだけで作る(実装は Step 6)。`mod os_ca;` は Step 5 で足す。

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{DbTls, DbTlsMode};
    use crate::tls_testutil::TestPki;
    use rustls::pki_types::{pem::PemObject, CertificateDer};

    fn count(pem: &str) -> usize {
        CertificateDer::pem_slice_iter(pem.as_bytes())
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap()
            .len()
    }

    #[test]
    fn merge_returns_none_when_nothing_is_given() {
        assert_eq!(merge_root_pems(None, None), None);
        assert_eq!(merge_root_pems(Some("  \n".into()), Some("")), None);
    }

    #[test]
    fn merge_passes_a_single_source_through_trimmed() {
        let p = TestPki::new(&["127.0.0.1"]).ca_pem;
        assert_eq!(
            merge_root_pems(None, Some(&format!("\n{p}\n"))).as_deref(),
            Some(p.trim())
        );
        assert_eq!(
            merge_root_pems(Some(format!(" {p} ")), None).as_deref(),
            Some(p.trim())
        );
    }

    #[test]
    fn merge_concatenates_os_and_user_certificates() {
        let a = TestPki::new(&["127.0.0.1"]).ca_pem;
        let b = TestPki::unrelated_ca_pem();
        let merged = merge_root_pems(Some(a.clone()), Some(&b)).unwrap();
        assert_eq!(count(&merged), 2);
        assert!(!merged.contains("\n\n"), "blank line in {merged:?}");
    }

    fn tls(mode: DbTlsMode, ca_pem: Option<&str>) -> DbTls {
        DbTls {
            mode,
            ca_pem: ca_pem.map(str::to_string),
        }
    }

    /// `Prefer` / `Require` は証明書を検証しないので、設定の CA があっても何も渡さない。
    #[tokio::test]
    async fn non_verify_modes_pass_nothing() {
        let p = TestPki::new(&["127.0.0.1"]).ca_pem;
        for mode in [DbTlsMode::Prefer, DbTlsMode::Require] {
            assert_eq!(root_pem_for_connect(&tls(mode, Some(&p))).await, None, "{mode:?}");
            assert_eq!(root_pem_for_connect(&tls(mode, None)).await, None, "{mode:?}");
        }
    }

    /// デスクトップでは OS の CA を足さないので、検証系のモードは設定の CA だけを渡す(従来と同じ)。
    /// CA が無ければ `None`(OS のストアは sqlx が自分で読む)。
    #[cfg(not(target_os = "android"))]
    #[tokio::test]
    async fn verify_modes_pass_only_the_configured_ca_on_desktop() {
        let p = TestPki::new(&["127.0.0.1"]).ca_pem;
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            assert_eq!(
                root_pem_for_connect(&tls(mode, Some(&p))).await.as_deref(),
                Some(p.as_str()),
                "{mode:?}"
            );
            assert_eq!(root_pem_for_connect(&tls(mode, None)).await, None, "{mode:?}");
        }
        assert_eq!(os_ca_pem(), None);
    }
}
```

- [ ] **Step 5: 失敗することを確かめる**

`src-tauri/src/lib.rs` の `mod network_status;` の次に `mod os_ca;` を足す(アルファベット順)。

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib os_ca 2>&1 | grep -E "^error" | sort | uniq -c`
Expected: `cannot find function 'merge_root_pems'` / `'root_pem_for_connect'` / `'os_ca_pem'` のコンパイルエラー。

- [ ] **Step 6: `os_ca.rs` を実装する**

`src-tauri/src/os_ca.rs` の先頭(テストモジュールの前)に追加する。

```rust
//! DB 接続(sqlx)の検証系の TLS モードで信頼する CA(Issue #741)。
//!
//! sqlx の TLS ルートは `rustls-native-certs` で、Android では OS の CA(システム CA・ユーザー CA)を 0 件しか読めない
//! (探索先が合わない)。そこで Android では、`java.security.KeyStore("AndroidCAStore")` から OS の CA を取り出して、
//! 設定の CA(PEM)と連結して sqlx に渡す。デスクトップは sqlx が OS のストアを自分で読むので、何も足さない。

use crate::domain::DbTls;

/// OS の CA と、設定の CA(PEM)を連結する。どちらも無ければ `None`。純粋な関数。
pub(crate) fn merge_root_pems(os: Option<String>, user: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = [os.as_deref(), user]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

/// sqlx に渡すルート(PEM)。検証系のモードのときだけ、OS の CA(Android のみ)+ 設定の CA。
/// `Prefer` / `Require` は証明書を検証しないので、何も渡さず、OS の CA も取り出さない。
pub(crate) async fn root_pem_for_connect(tls: &DbTls) -> Option<String> {
    if !tls.mode.verifies() {
        return None;
    }
    merge_root_pems(os_ca_pem_blocking().await, tls.ca_pem.as_deref())
}

/// Android の JNI は同期でブロックするので、`spawn_blocking` に入れる。デスクトップでは何もしない。
#[cfg(target_os = "android")]
async fn os_ca_pem_blocking() -> Option<String> {
    tokio::task::spawn_blocking(os_ca_pem).await.ok().flatten()
}

#[cfg(not(target_os = "android"))]
async fn os_ca_pem_blocking() -> Option<String> {
    None
}

/// Android の OS の CA(システム CA とユーザー CA)を PEM にして返す。Android 以外は `None`。
/// 取り出せなかったときも `None`(警告を出す)。検証は省かない: ルートは設定の CA だけになり、足りなければ接続が失敗する。
pub(crate) fn os_ca_pem() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android::os_ca_pem()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}
```

(`mod android` は Task 2。)

- [ ] **Step 7: 両バックエンドを `root_pem_for_connect` に切り替える**

`src-tauri/src/store/postgres_backend.rs` の `connect` で、次を置き換える。

```rust
        if let Some(pem) = params.tls.ca_pem_for_connect() {
            opts = opts.ssl_root_cert_from_pem(pem.as_bytes().to_vec());
        }
```
↓
```rust
        // 検証系のモードのときだけ、OS の CA(Android のみ)+ 設定の CA を渡す(Issue #741)。
        if let Some(pem) = crate::os_ca::root_pem_for_connect(&params.tls).await {
            opts = opts.ssl_root_cert_from_pem(pem.into_bytes());
        }
```

`src-tauri/src/store/mysql_backend.rs` の `connect` も同様に置き換える。

```rust
        if let Some(pem) = params.tls.ca_pem_for_connect() {
            opts = opts.ssl_ca_from_pem(pem.as_bytes().to_vec());
        }
```
↓
```rust
        // 検証系のモードのときだけ、OS の CA(Android のみ)+ 設定の CA を渡す(Issue #741)。
        if let Some(pem) = crate::os_ca::root_pem_for_connect(&params.tls).await {
            opts = opts.ssl_ca_from_pem(pem.into_bytes());
        }
```

- [ ] **Step 8: テストが通ることと、デスクトップの挙動が変わらないことを確かめる**

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib 2>&1 | grep -E "^error|^warning: unused|test result|FAILED"`
Expected: `test result: ok.`(全体 PASS。コンパイルの警告なし)。`DbTls::ca_pem_for_connect` は本番のコードから呼ばれなくなるが、`domain` は `#![allow(dead_code, unused_imports)]` で、既存のテストも使うので、警告は出ない。出た場合は、`ca_pem_for_connect` を削除せずに、まず原因を確かめる(`root_pem_for_connect` が `tls.ca_pem` を直接使うので、この関数と二重に持たないよう、どちらかに寄せるのが目的)。

実 DB の TLS テスト(デスクトップで従来と同じ結果になること)を 1 つ流す。

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib postgres_backend::tests::tls_modes_against_a_private_ca_server -- --ignored --test-threads=2 2>&1 | grep -E "test result|panicked"`
Expected: `1 passed`。終わったら `docker ps -a --format '{{.ID}} {{.Image}}' | grep -i postgres` で残りを確かめ、残っていれば ID を指定して `docker rm -fv <id>`。

- [ ] **Step 9: 整形してコミットする**

```bash
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src
git commit -m "feat(cache): 検証系のTLSでOSのCAと設定のCAを連結して渡す(Androidの取り出しは次)

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 2: Android の OS の CA を JNI で取り出す

**Files:**
- Modify: `src-tauri/src/os_ca.rs`(`#[cfg(target_os = "android")] mod android` を足す)

**Interfaces:**
- Consumes: Task 1 の `der_to_pem`、`os_ca_pem()` が `android::os_ca_pem()` を呼ぶ形。
- Produces: `os_ca::android::os_ca_pem() -> Option<String>`(`pub(super)`)。

この Task のコードは Android 専用で、ホストのテストでは走らない。`cargo check --target …-android` で型を、Task 5 のエミュレーターで動作を確かめる。

- [ ] **Step 1: Android のモジュールを書く**

`src-tauri/src/os_ca.rs` の `os_ca_pem()` の後ろ(テストモジュールの前)に追加する。

```rust
#[cfg(target_os = "android")]
mod android {
    use crate::domain::db_tls::der_to_pem;
    use jni::errors::Error as JniError;
    use jni::objects::{JByteArray, JObject};
    use jni::refs::Reference;
    use jni::{jni_sig, jni_str, Env, JValue};

    /// `KeyStore.aliases()` を回す回数の上限。`nextElement` が失敗し続けても無限に回らないようにする。
    const MAX_ALIASES: usize = 4096;

    pub(super) fn os_ca_pem() -> Option<String> {
        match os_ca_der() {
            Ok(ders) if !ders.is_empty() => {
                log::debug!("Android の OS の CA を {} 件取り出した", ders.len());
                Some(der_to_pem(&ders))
            }
            Ok(_) => {
                log::warn!("Android の OS の CA が 0 件だった。設定の CA(PEM)だけで検証する");
                None
            }
            Err(e) => {
                log::warn!("Android の OS の CA を取り出せなかった: {e}。設定の CA(PEM)だけで検証する");
                None
            }
        }
    }

    /// `tls.rs` の `init_android()` と同じく、tao が `ndk_context` に入れた JavaVM を借りる(`ndk_context` は初期化しない)。
    fn os_ca_der() -> Result<Vec<Vec<u8>>, String> {
        let ctx = ndk_context::android_context();
        // SAFETY: tao が `initialize_android_context` で入れた、プロセスの間ずっと有効な JavaVM のポインタ。
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) };
        vm.attach_current_thread(|env| -> Result<Vec<Vec<u8>>, JniError> {
            let result = collect_ca_der(env);
            // 保留中の Java の例外を残さない(次の JNI 呼び出しや、他のコードを壊さないため)。
            if env.exception_check() {
                env.exception_clear();
            }
            result
        })
        .map_err(|e| e.to_string())
    }

    /// `KeyStore.getInstance("AndroidCAStore")` の全 alias の証明書(DER)。システム CA とユーザー CA の両方が入る。
    fn collect_ca_der(env: &mut Env<'_>) -> Result<Vec<Vec<u8>>, JniError> {
        let class = env.find_class(jni_str!("java/security/KeyStore"))?;
        let kind = env.new_string("AndroidCAStore")?;
        let keystore = env
            .call_static_method(
                &class,
                jni_str!("getInstance"),
                jni_sig!("(Ljava/lang/String;)Ljava/security/KeyStore;"),
                &[JValue::Object(&kind)],
            )?
            .l()?;
        // `load(null, null)`: 入力ストリームもパスワードも無い(AndroidCAStore は OS が持つ)。
        env.call_method(
            &keystore,
            jni_str!("load"),
            jni_sig!("(Ljava/io/InputStream;[C)V"),
            &[
                JValue::Object(&JObject::null()),
                JValue::Object(&JObject::null()),
            ],
        )?;
        let aliases = env
            .call_method(
                &keystore,
                jni_str!("aliases"),
                jni_sig!("()Ljava/util/Enumeration;"),
                &[],
            )?
            .l()?;

        let mut out = Vec::new();
        for _ in 0..MAX_ALIASES {
            let more = env
                .call_method(
                    &aliases,
                    jni_str!("hasMoreElements"),
                    jni_sig!("()Z"),
                    &[],
                )?
                .z()?;
            if !more {
                break;
            }
            // alias ごとにローカル参照を解放する(既定の上限 512 を、130 件超の alias で超えるため)。
            let one = env.with_local_frame(16, |env| -> Result<Option<Vec<u8>>, JniError> {
                let alias = env
                    .call_method(
                        &aliases,
                        jni_str!("nextElement"),
                        jni_sig!("()Ljava/lang/Object;"),
                        &[],
                    )?
                    .l()?;
                let cert = env
                    .call_method(
                        &keystore,
                        jni_str!("getCertificate"),
                        jni_sig!("(Ljava/lang/String;)Ljava/security/cert/Certificate;"),
                        &[JValue::Object(&alias)],
                    )?
                    .l()?;
                if cert.is_null() {
                    return Ok(None);
                }
                let encoded = env
                    .call_method(&cert, jni_str!("getEncoded"), jni_sig!("()[B"), &[])?
                    .l()?;
                let encoded = env.cast_local::<JByteArray>(encoded)?;
                Ok(Some(env.convert_byte_array(&encoded)?))
            });
            match one {
                Ok(Some(der)) => out.push(der),
                Ok(None) => {}
                Err(e) => {
                    // 1 件の失敗で全部を捨てない。例外を消して、次の alias へ進む。
                    if env.exception_check() {
                        env.exception_clear();
                    }
                    log::debug!("AndroidCAStore の alias を 1 件飛ばした: {e}");
                }
            }
        }
        Ok(out)
    }
}
```

- [ ] **Step 2: Android 向けの型を確かめる**

NDK の clang を渡す(`ring` と `llama.cpp` の C ビルドは `--no-default-features --features custom-protocol` で避ける)。メモリは `grep -E "MemAvailable|SwapFree" /proc/meminfo; head -1 /proc/pressure/memory` で確かめてから流す。

```bash
NDK=$(ls -d ~/Android/Sdk/ndk/27.* | tail -1)
export ANDROID_NDK_ROOT=$NDK ANDROID_NDK_HOME=$NDK NDK_HOME=$NDK ANDROID_PLATFORM=android-26
BIN=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
export PATH=$BIN:$PATH CC_aarch64_linux_android=$BIN/aarch64-linux-android26-clang AR_aarch64_linux_android=$BIN/llvm-ar
cd src-tauri && CARGO_BUILD_JOBS=4 cargo check --lib --target aarch64-linux-android --no-default-features --features custom-protocol 2>&1 | grep -E "^(error|warning: unused)|os_ca|Finished" | head -20
```

Expected: `Finished`。`os_ca.rs` に関する警告・エラーが無い。コンパイルエラーが出たら、`jni` 0.22.4 の API(`~/.cargo/registry/src/*/jni-0.22.4/src/env.rs` の `find_class`(694 行付近)、`call_method`(2899)、`call_static_method`(2956)、`with_local_frame`(2138)、`cast_local`(1864)、`convert_byte_array`(3368))に合わせて直す。想定される差: `JValue::Object` に渡す参照の型、`JObject::null()` の渡し方、`with_local_frame` のクロージャの引数、`jni_sig!` に生のシグネチャ文字列を渡せること(`jni-0.22.4/docs/macros/jni_sig.md`)。直したら、Task の Interfaces は変えない。

- [ ] **Step 3: デスクトップのビルドとテストが壊れていないことを確かめる**

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib os_ca 2>&1 | grep -E "^error|test result"`
Expected: `test result: ok. 5 passed`(`merge` 3 件 + `non_verify_modes_pass_nothing` + `verify_modes_pass_only_the_configured_ca_on_desktop`)。

- [ ] **Step 4: 整形してコミットする**

```bash
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src/os_ca.rs
git commit -m "feat(android): JNIでAndroidCAStoreのOSのCAを取り出す

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 3: 「Android で PEM 必須」をやめる(Rust)

**Files:**
- Modify: `src-tauri/src/domain/db_tls.rs`(`validated`、テスト)
- Modify: `src-tauri/src/domain/cache_backend.rs`(`with_validated_tls`、テスト)
- Modify: `src-tauri/src/commands/cache_backend.rs`

**Interfaces:**
- Produces: `DbTls::validated(self) -> Result<DbTls>`、`CacheBackendConfig::with_validated_tls(self) -> Result<Self>`。

- [ ] **Step 1: テストを新しい形に書き換える(RED)**

`src-tauri/src/domain/db_tls.rs` の `android_requires_a_ca_for_verify_modes_only` を、次に置き換える。

```rust
    /// 検証系のモードでも、CA(PEM)が無くてよい(デスクトップは OS のストアを、Android は JNI で取り出した OS の CA を使う)。
    #[test]
    fn verify_modes_do_not_require_a_ca() {
        for mode in [
            DbTlsMode::Prefer,
            DbTlsMode::Require,
            DbTlsMode::VerifyCa,
            DbTlsMode::VerifyFull,
        ] {
            let t = DbTls { mode, ca_pem: None }.validated().unwrap();
            assert_eq!(t.ca_pem, None, "{mode:?}");
        }
    }
```

残りのテストの呼び出しも、引数なしに直す。

```bash
cd src-tauri && sed -i 's/\.validated(false)/.validated()/g; s/\.validated(true)/.validated()/g; s/with_validated_tls(false)/with_validated_tls()/g; s/with_validated_tls(true)/with_validated_tls()/g' src/domain/db_tls.rs src/domain/cache_backend.rs
grep -n "validated(\(false\|true\))\|with_validated_tls(\(false\|true\))" -r src | head
```
Expected: grep が何も出さない(`commands/cache_backend.rs` の `cfg!(target_os = "android")` は次の Step)。

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib db_tls 2>&1 | grep -E "^error" | sort | uniq -c`
Expected: `this method takes 1 argument but 0 arguments were supplied`(`validated` / `with_validated_tls`)のコンパイルエラー。

- [ ] **Step 2: 実装を直す(GREEN)**

`src-tauri/src/domain/db_tls.rs` の `validated` を、次にする。

```rust
    /// 保存・接続の前に呼ぶ。`ca_pem` を検証して前後の空白を落とす(空白だけなら `None`)。
    /// 検証系のモードでも `ca_pem` は要らない: デスクトップは sqlx が OS のストアを読み、Android は
    /// `os_ca.rs` が JNI で OS の CA を取り出して足す(Issue #741)。
    pub fn validated(mut self) -> Result<Self> {
        self.ca_pem = match self.ca_pem.as_deref() {
            Some(raw) => validate_ca_pem(raw)?,
            None => None,
        };
        Ok(self)
    }
```

`src-tauri/src/domain/cache_backend.rs` の `with_validated_tls` を、引数なしにして、中の `tls.validated(android)?` を `tls.validated()?` にする。

```rust
    /// 保存・接続の前に、`tls` の CA(PEM)を検証して正規化する(`DbTls::validated`)。
    pub fn with_validated_tls(self) -> Result<Self> {
```

`src-tauri/src/commands/cache_backend.rs` の呼び出しを直す。

```rust
    let config = config.with_validated_tls().map_err(|e| e.to_string())?;
```
(元の `.with_validated_tls(cfg!(target_os = "android"))` の 3 行を置き換える。直前のコメントは「CA(PEM)を検証して正規化する(Issue #540)。接続する前に、不正な入力を弾く。失敗したらバックエンドも設定も変えない。保存するのは、この正規化後の値。」に直す。)

Run: `cd src-tauri && CARGO_BUILD_JOBS=4 cargo test --lib 2>&1 | grep -E "^error|test result|FAILED"`
Expected: `test result: ok.`(全体 PASS)。

- [ ] **Step 3: 整形してコミットする**

```bash
cd src-tauri && cargo +stable fmt --all && cd .. && git add src-tauri/src
git commit -m "refactor(cache): 検証系のTLSでAndroidのPEM必須をやめる

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 4: 設定画面のスマホ用の保存停止とヒントを外す(フロントエンド)

**Files:**
- Modify: `frontend/src/ui/settings/CacheBackendSettings.svelte`
- Modify: `frontend/src/ui/settings/CacheBackendSettings.test.ts`

- [ ] **Step 1: テストを書き換える(RED)**

`frontend/src/ui/settings/CacheBackendSettings.test.ts` の `platformMock`(`isMobilePlatform` の差し替え)は、そのまま残す(新しいテストが、スマホ扱いでも保存できることを確かめるのに使う)。

「スマホでは、検証系のモードで PEM が空だと保存できず、理由を出す」のテストを、次に置き換える。

```ts
  it("スマホでも、検証系のモードで PEM が空のまま保存できる(OS の CA を使う)。ヒントは出さない", async () => {
    platformMock.isMobilePlatform = true;
    load({
      type: "postgres",
      host: "db",
      port: 5432,
      database: "t",
      user: "u",
      tls: { mode: "verifyFull", caPem: null },
    });
    const set = vi.spyOn(commands, "setCacheBackend").mockResolvedValue(ok(null));
    const { findByTestId, getByRole, queryByTestId, getByLabelText } = render(CacheBackendSettings);
    await findByTestId("db-tls-ca-pem");

    expect(queryByTestId("db-tls-android-hint")).toBeNull();
    const save = getByRole("button", { name: "保存して切り替え" }) as HTMLButtonElement;
    expect(save.disabled).toBe(false);

    await fireEvent.input(getByLabelText("パスワード"), { target: { value: "pw" } });
    await fireEvent.click(save);
    await vi.waitFor(() => expect(set).toHaveBeenCalledTimes(1));
    expect(set.mock.calls[0][0]).toMatchObject({ type: "postgres", tls: { mode: "verifyFull", caPem: null } });
  });
```

Run: `cd frontend && npx vitest run src/ui/settings/CacheBackendSettings.test.ts 2>&1 | grep -E "✓|×|Tests "`
Expected: 新しいテストが FAIL する(`save.disabled` が `true`、または `db-tls-android-hint` が出ている。スマホ扱いで PEM が空だと、現状は保存を止めるため)。他のテストは PASS。

- [ ] **Step 2: コンポーネントから外す**

`frontend/src/ui/settings/CacheBackendSettings.svelte` から、次を削除する。
- `import { isMobilePlatform } from "../../lib/platform";`
- `needsCa` と `missingCa` の `$derived`(コメントを含む 5 行)
- `{#if needsCa} … data-testid="db-tls-android-hint" … {/if}` のブロック
- 保存ボタンの `disabled={busy || loading || missingCa}` を `disabled={busy || loading}` に

```bash
cd frontend && grep -n "isMobilePlatform\|needsCa\|missingCa\|android-hint" src/ui/settings/CacheBackendSettings.svelte
```
Expected: 何も出ない。

- [ ] **Step 3: テストと型・lint を通す**

```bash
cd frontend && npx vitest run src/ui/settings/CacheBackendSettings.test.ts src/lib/dbTls.test.ts 2>&1 | grep -E "✓|×|Tests "
pnpm check 2>&1 | tail -2; pnpm lint 2>&1 | tail -2; pnpm test 2>&1 | grep -E "Test Files|Tests "
```
Expected: すべて PASS(`pnpm check` の警告は、既存の `UrlPreviewCard.svelte` の 1 件だけ)。

- [ ] **Step 4: コミットする**

```bash
git add frontend/src/ui/settings/CacheBackendSettings.svelte frontend/src/ui/settings/CacheBackendSettings.test.ts
git commit -m "feat(ui): AndroidでもPEMなしで検証系のTLSモードを保存できるようにする

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 5: ドキュメントと、Android エミュレーターでの確認

**Files:**
- Modify: `docs/guide/user-guide.md`
- Modify: `CLAUDE.md`
- Modify: `docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md`

- [ ] **Step 1: ドキュメントを直す**

`docs/guide/user-guide.md` の TLS の箇条書きにある「Androidでは、DBへの接続でOSのCAを使えないため、検証するモードではCA証明書(PEM)の入力が必須です。」を、次に置き換える。

```
Androidでも、OSのCA(システムCAと、設定画面から入れたユーザーCA)を信頼します。
```

`CLAUDE.md` の `tls.rs` の段落(「`sqlx`(DB キャッシュ)は …」)の、Android についての文を置き換える。

```
Android は `rustls-native-certs` が OS のストアを探せない(探索先が Termux のパスと `/etc/ssl/certs` だけ)ので、`os_ca.rs` が JNI で `java.security.KeyStore("AndroidCAStore")`(システム CA + ユーザー CA)を取り出して足す(Issue #741。Kotlin の変更なし。alias ごとに `with_local_frame` でローカル参照を解放する。取り出せなければ警告を出し、設定の `ca_pem` だけで検証する=検証は省かない)。
```
(元の「Android は `rustls-native-certs` が OS のストアを探せない(…ユーザー CA はアプリが直接読めない)ので、検証系のモードは `ca_pem` が必須(`DbTls::validated(true)`)。」を置き換える。)

`docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md` の「Android」の節の先頭に、次の 1 行を足す。

```
> **更新(Issue #741)**: この節の「Android は検証系のモードで PEM 必須」は、`os_ca.rs`(JNI で `AndroidCAStore` から OS の CA を取り出す)で解消した。また、ユーザー CA の置き場所が「アプリから読めない」という記述は、`run-as` で測った誤りだった(実プロセスはグループ `everybody` を持つ)。詳細は `2026-12-03-issue-741-android-os-ca-design.md`。
```

```bash
git add docs/guide/user-guide.md CLAUDE.md docs/superpowers/specs/2026-12-03-issue-540-db-tls-mode-design.md
git commit -m "docs(cache): AndroidでOSのCAを使えるようになった記述に直す

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

- [ ] **Step 2: 全体のテスト・整形・clippy・Android のビルド**

```bash
cd src-tauri
cargo +stable fmt --all -- --check && echo fmt-ok
CARGO_BUILD_JOBS=4 cargo "+$(cat clippy-toolchain)" clippy --all-targets -- -D warnings 2>&1 | tail -3
CARGO_BUILD_JOBS=4 cargo test --lib 2>&1 | grep -E "^test result|FAILED"
```
Expected: `fmt-ok`、clippy の指摘なし、`test result: ok.`。

Android 向けの clippy も流す(CI の `android-build` / clippy ジョブが見る対象)。Task 2 の NDK の環境変数を設定して:

```bash
CARGO_BUILD_JOBS=4 cargo "+$(cat clippy-toolchain)" clippy --lib --target aarch64-linux-android --no-default-features --features custom-protocol -- -D warnings 2>&1 | grep -E "os_ca|^error" | head
```
Expected: `os_ca.rs` に関する指摘なし(`--no-default-features` による `translate` の警告は無関係なので、`-D warnings` で落ちる場合は `os_ca` の行だけを見る)。

- [ ] **Step 3: エミュレーターで確認するための APK をビルドする(単独で)**

Docker とエミュレーターを止めた状態で、`free` ではなく `grep -E "MemAvailable|SwapFree|^Zswap" /proc/meminfo; head -1 /proc/pressure/memory` を確かめる(PSI が 0 付近、MemAvailable に余裕)。

```bash
cd src-tauri
export JAVA_HOME=/usr/lib/jvm/java-21-openjdk ANDROID_HOME=$HOME/Android/Sdk ANDROID_SDK_ROOT=$HOME/Android/Sdk
NDK=$HOME/Android/Sdk/ndk/27.2.12479018; export NDK_HOME=$NDK ANDROID_NDK_HOME=$NDK ANDROID_NDK_ROOT=$NDK ANDROID_PLATFORM=android-26
(cd ../frontend && pnpm build >/dev/null 2>&1)
CARGO_BUILD_JOBS=4 systemd-run --user --scope -q -p MemoryMax=9G -p MemoryHigh=7G cargo tauri android build --debug --target x86_64 --apk 2>&1 | tail -4
(cd gen/android && ./gradlew --stop 2>&1 | tail -1)
```
Expected: `Finished 1 APK at: …/app-universal-debug.apk`。

- [ ] **Step 4: 私的 CA の TLS Postgres を用意する(SAN は `10.0.2.2`)**

```bash
P=$HOME/.cache/ts741-pki; rm -rf $P; mkdir -p $P; cd $P
openssl req -x509 -newkey rsa:2048 -nodes -keyout ca.key -out ca.crt -days 2 -subj "/CN=tsumugi-741-test-ca" -addext "basicConstraints=critical,CA:TRUE" 2>/dev/null
openssl req -newkey rsa:2048 -nodes -keyout server.key -out server.csr -subj "/CN=10.0.2.2" 2>/dev/null
printf "subjectAltName=IP:10.0.2.2\n" > ext.cnf
openssl x509 -req -in server.csr -CA ca.crt -CAkey ca.key -CAcreateserial -out server.crt -days 2 -extfile ext.cnf 2>/dev/null
chmod 644 server.key
docker run -d --name tsumugi-741-pg-tls -v $P:/certs:ro -e POSTGRES_PASSWORD=postgres -p 127.0.0.1:55432:5432 --entrypoint sh postgres:11-alpine -c 'cp /certs/server.crt /certs/server.key /var/lib/postgresql/ && chown postgres /var/lib/postgresql/server.* && chmod 600 /var/lib/postgresql/server.key && exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/var/lib/postgresql/server.crt -c ssl_key_file=/var/lib/postgresql/server.key'
sleep 9; docker exec tsumugi-741-pg-tls psql -U postgres -tAc "show ssl"
```
Expected: `on`。

- [ ] **Step 5: エミュレーターを起動して、アプリを入れる**

```bash
ANDROID_AVD_HOME=$HOME/.config/.android/avd setsid systemd-run --user --scope -q -p MemoryHigh=5500M -p MemoryMax=6G -p MemorySwapMax=0 $HOME/Android/Sdk/emulator/emulator -avd tsumugi-verify -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect -read-only -no-snapshot -port 5570 -memory 2048 > $P/emulator.log 2>&1 &
for i in $(seq 1 45); do b=$(timeout 30 adb -s emulator-5570 shell getprop sys.boot_completed 2>/dev/null | tr -d '\r'); [ "$b" = "1" ] && break; sleep 4; done; echo boot=$b
APK=$(cd /home/onodai145/repos/github.com/onodai145/tsumugi/src-tauri && pwd)/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
timeout 280 adb -s emulator-5570 install -r -t $APK | tail -1
adb -s emulator-5570 shell am start -n com.onodai.tsumugi.debug/com.onodai.tsumugi.MainActivity >/dev/null; sleep 22
PID=$(adb -s emulator-5570 shell pidof com.onodai.tsumugi.debug | tr -d '\r'); adb -s emulator-5570 forward tcp:9334 localabstract:webview_devtools_remote_$PID
```
Expected: `boot=1`、`Success`。CDP の小さなヘルパー(`$P/cdp.mjs`)を、前回と同じ内容で作る:

```bash
cat > $P/cdp.mjs <<'EOF'
const list = await (await fetch("http://127.0.0.1:9334/json/list")).json();
const page = list.find((p) => p.type === "page") ?? list[0];
const ws = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression: process.argv[2], awaitPromise: true, returnByValue: true } }));
const t = setTimeout(() => { console.log("timeout"); process.exit(2); }, 25000);
ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) { clearTimeout(t); console.log(JSON.stringify(d.result?.result?.value ?? d.result ?? d.error)); ws.close(); process.exit(0); } };
EOF
cdp(){ timeout 30 node $P/cdp.mjs "$1"; }
cdp 'document.title+" "+innerWidth+"x"+innerHeight'
```

- [ ] **Step 6: 設定画面を開き、PEM なしの `VerifyFull` を試す(CA を入れる前は失敗する)**

```bash
cdp 'document.querySelector("[data-testid=app-menu-trigger]").click(); 1'; sleep 1
cdp 'document.querySelector("[data-testid=app-menu-open-settings]").click(); 1'; sleep 2
cdp 'document.querySelector("[data-testid=settings-tab-data]").click(); 1'; sleep 2
cdp '[...document.querySelectorAll("input[type=radio]")].find(i=>i.value==="postgres").click(); 1'; sleep 1
cdp '(window.__setv=(label,val)=>{const l=[...document.querySelectorAll("label")].find(l=>l.querySelector("span")&&l.querySelector("span").textContent===label); const i=l.querySelector("input,textarea"); const p=i.tagName==="TEXTAREA"?HTMLTextAreaElement.prototype:HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(p,"value").set.call(i,val); i.dispatchEvent(new Event("input",{bubbles:true})); return i.value}, window.__save=()=>{[...document.querySelectorAll("button")].find(b=>b.textContent.includes("保存して切り替え")).click()}, window.__alert=()=>{const a=document.querySelector("[role=alert]"); return {alert:a?a.textContent:null, ok:document.body.innerText.includes("切り替えました")}}, 1)'
cdp 'window.__setv("ホスト","10.0.2.2"); window.__setv("ポート","55432"); window.__setv("データベース名","postgres"); window.__setv("ユーザー名","postgres"); window.__setv("パスワード","postgres"); document.querySelector("[data-testid=db-tls-mode-verifyFull]").click(); 1'; sleep 1
cdp 'JSON.stringify({hint:!!document.querySelector("[data-testid=db-tls-android-hint]"), saveDisabled:[...document.querySelectorAll("button")].find(b=>b.textContent.includes("保存して切り替え")).disabled})'
cdp 'window.__save(); 1'; sleep 8
cdp 'JSON.stringify(window.__alert())'
```
Expected:
- ヒントなし、保存ボタンは有効(`{"hint":false,"saveDisabled":false}`)。
- 保存の結果は、`TLS の接続に失敗しました: … UnknownIssuer`(私的 CA はまだ OS に入っていない。OS の CA の取り出しで落ちたり、パニックしたりしていない。アプリが生きていること = `cdp` が応答すること)。

- [ ] **Step 7: ユーザー CA を入れて、PEM なしで成功することを確かめる**

`adb root` で、ユーザー CA の置き場所に、`subject_hash_old` の名前で CA を置く(ロック画面と設定画面の操作を省く。`-read-only` のエミュレーターなので、終了時に破棄される)。

```bash
H=$(openssl x509 -in $P/ca.crt -noout -subject_hash_old)
timeout 40 adb -s emulator-5570 root | tail -1; sleep 3
adb -s emulator-5570 shell "mkdir -p /data/misc/user/0/cacerts-added"
adb -s emulator-5570 shell "cat > /data/misc/user/0/cacerts-added/$H.0" < $P/ca.crt
adb -s emulator-5570 shell "chmod 644 /data/misc/user/0/cacerts-added/$H.0; restorecon /data/misc/user/0/cacerts-added/$H.0; ls -lZ /data/misc/user/0/cacerts-added/"
timeout 40 adb -s emulator-5570 unroot | tail -1; sleep 4
cdp 'window.__save(); 1'; sleep 8
cdp 'JSON.stringify(window.__alert())'
docker exec tsumugi-741-pg-tls psql -U postgres -tAc "select s.ssl, count(*) from pg_stat_ssl s join pg_stat_activity a using(pid) where a.datname='postgres' and a.pid<>pg_backend_pid() group by s.ssl"
```
Expected: `{"alert":null,"ok":true}`(切り替えに成功)、サーバー側は `t|2`(アプリの接続 2 本が TLS)。PEM 欄は空のまま。

`ok:false`(`UnknownIssuer` のまま)の場合の切り分け(成功するまで次へ進まない):
1. `adb -s emulator-5570 logcat -d | grep -iE "AndroidCAStore|OS の CA"` で、`OS の CA を … 件取り出した` / `0 件` / `取り出せなかった` のどれが出ているかを見る(アプリのログが logcat に出ない場合は、アプリを `force-stop` して起動し直してから、同じ操作をやり直す)。
2. alias に `user:` のものが無い(ユーザー CA を AndroidCAStore が返していない)場合は、`adb` でファイルを置く方法が実際のユーザー CA の追加と違う可能性がある。設定アプリから CA を入れる(`adb push` で `Download` に置き、`am start -a android.settings.SECURITY_SETTINGS` から「資格情報のインストール」。画面ロックの設定が要る)ことを試し、結果を計画のこの Step に追記する。それでも返らなければ、仕様の前提が違うので、ここで止めて報告する。

- [ ] **Step 8: PEM を入力した場合も、引き続き成功することを確かめる(OS の CA に加えて信頼される)**

別の CA(無関係)を PEM に入れても、ユーザー CA があれば通ること、サーバーの CA を PEM に入れても通ることを確かめる。

```bash
PEMJS=$(python3 -c 'import json,sys;print(json.dumps(open(sys.argv[1]).read()))' $P/ca.crt)
cdp "window.__setv(\"CA 証明書(PEM)\", $PEMJS); window.__setv(\"パスワード\",\"postgres\"); 1"; sleep 1
cdp 'window.__save(); 1'; sleep 8
cdp 'JSON.stringify(window.__alert())'
```
Expected: `{"alert":null,"ok":true}`。

- [ ] **Step 9: 後片付けと、`git status`**

```bash
adb -s emulator-5570 forward --remove tcp:9334 2>/dev/null
timeout 30 adb -s emulator-5570 emu kill | tail -1; sleep 8; adb devices | grep -c emulator-5570
docker rm -fv tsumugi-741-pg-tls | cut -c1-12
rm -rf $HOME/.cache/ts741-pki
docker ps -a --format '{{.ID}} {{.Image}}' | grep -i "postgres\|mysql\|maria"
cd /home/onodai145/repos/github.com/onodai145/tsumugi && git status --short | grep -v "^??"
```
Expected: エミュレーターが 0 件、コンテナが残っていない、追跡対象のファイルに変更がない。

結果(Step 6〜8 の出力)を、PR の本文の「検証」に使うので控えておく。コミットするものは無い(確認だけ)。
