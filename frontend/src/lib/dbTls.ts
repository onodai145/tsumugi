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
