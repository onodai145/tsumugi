// MML 入力欄の「サンプル」ボタンが入れる例(Issue #500)。本体は mmlSampleData.json で、
// Rust 側のテスト(frontend_samples_parse_within_limits)が実際のパーサーと上限で通ることを確かめる。
// JSON の `label` は、表示する文言のキー(messages/ja.json)。
import data from "./mmlSampleData.json";
import { t, type MessageKey } from "./i18n";

export interface MmlSample {
  id: string;
  label: () => string;
  mml: string;
}

export const MML_SAMPLES: readonly MmlSample[] = data.map((s) => ({ ...s, label: () => t(s.label as MessageKey) }));
