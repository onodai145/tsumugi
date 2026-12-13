// キャッシュ DB(Postgres / MySQL)の TLS 設定(Issue #540)。
// Rust 側の `#[serde(default)]` のフィールドは、生成される TS では省略可能になる。欠けた項目は、
// ここで既定値(検証なし + CA なし)を補ってから使う(`speechDefaults.ts` と同じ作法)。
import type { DbTls, DbTlsMode } from "../bindings/tauri.gen";
import { t } from "./i18n";

export interface DbTlsValue {
  mode: DbTlsMode;
  /** 入力欄の値。未設定は空文字。 */
  caPem: string;
}

export const DB_TLS_MODES: { value: DbTlsMode; label: () => string; description: () => string }[] = [
  {
    value: "prefer",
    label: () => t("lib_db_tls_prefer"),
    description: () => t("lib_db_tls_prefer_desc"),
  },
  {
    value: "require",
    label: () => t("lib_db_tls_require"),
    description:
      () => t("lib_db_tls_require_desc"),
  },
  {
    value: "verifyCa",
    label: () => t("lib_db_tls_verify_ca"),
    description: () => t("lib_db_tls_verify_ca_desc"),
  },
  {
    value: "verifyFull",
    label: () => t("lib_db_tls_verify_full"),
    description: () => t("lib_db_tls_verify_full_desc"),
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

/**
 * 保存・切り替えのエラーに付ける見出し。
 * - `TLS error:` を含む: TLS の接続の失敗。証明書の検証の失敗だけでなく、サーバーが TLS を断った場合も含む。
 * - `invalid:` で始まる: 接続を試す前に Rust が弾いた入力の誤り(CA の PEM など。`Error::Invalid` の表示)。
 * - それ以外: 接続の失敗。
 */
export function dbErrorLabel(message: string): string {
  if (isTlsError(message)) return t("lib_db_error_tls");
  if (message.startsWith("invalid:")) return t("lib_db_error_input");
  return t("lib_db_error_connect");
}
