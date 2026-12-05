import type { LicenseBundle } from "./licenseTypes";

/** 第三者ライセンスの通知を読む(Issue #747)。このビルドに通知がなければ null。 */
export async function loadLicenses(fetchImpl: typeof fetch = fetch): Promise<LicenseBundle | null> {
  const res = await fetchImpl("/third-party-licenses.json");
  if (res.status === 404) return null;
  if (!res.ok) throw new Error(`ライセンスの読み込みに失敗しました(HTTP ${res.status})`);
  const body = await res.text();
  // 存在しないアセットには、Vite も Tauri も index.html を返す。
  if (body.trimStart().startsWith("<")) return null;
  return JSON.parse(body) as LicenseBundle;
}
