import { SECTION_LABELS } from "./sections";
import type { SearchEntry } from "./searchIndex";

/** 全角英数を半角にし(NFKC)、小文字にして、前後の空白を除く。ひらがな/カタカナは同一視しない。 */
export function normalizeQuery(s: string): string {
  return s.normalize("NFKC").toLowerCase().trim();
}

/**
 * 設定の項目を検索する。`セクション名 + 項目名` に対する部分一致で、空白(全角含む)で区切った語は AND。
 * 正規表現は使わない(入力の記号を文字どおりに扱う)。空・空白だけの入力は [] を返す。
 * 並びはインデックスの順(= ナビの順、セクション内は画面上の順)。
 */
export function searchSettings(
  index: readonly SearchEntry[],
  query: string,
  isVisible: (entry: SearchEntry) => boolean,
): SearchEntry[] {
  const terms = normalizeQuery(query).split(/\s+/).filter(Boolean);
  if (terms.length === 0) return [];
  return index.filter((entry) => {
    if (!isVisible(entry)) return false;
    const haystack = normalizeQuery(`${SECTION_LABELS[entry.section]()} ${entry.fieldLabel()}`);
    return terms.every((t) => haystack.includes(t));
  });
}
