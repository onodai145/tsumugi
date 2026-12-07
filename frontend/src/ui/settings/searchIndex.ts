import type { SectionId } from "./sections";

// 設定画面の検索インデックス(Issue #211)。手書きの静的な一覧で、DOM は走査しない。
//
// 設定項目を足す・消す・名前を変えるときの手順:
//  1. 項目の外側の要素に id="field-<セクション>-<名前>" を付ける(行は増やさず、既存の開始タグに属性を足す)。
//  2. このファイルに { section, fieldLabel, anchorId } を、画面上の並びの位置に足す。fieldLabel は画面の文言のまま。
//  3. 条件付きで表示される項目(別の項目の値によって出る、読み込み後に出る、など)は、常に描画される
//     親の項目と同じ anchorId にする。検索結果には出し、移動先は必ず DOM にある要素にする。
//  4. デスクトップでしか描画されない項目は desktopOnly: true を付ける。
//  5. `cd frontend && npx vitest run src/ui/Settings.search.test.ts` で整合を確認する。
// 検出できない漏れ: 項目にアンカーもインデックスも足さなかった場合(DOM に目印が無い)。手順 1・2 を必ず両方行う。
export interface SearchEntry {
  section: SectionId;
  fieldLabel: string;
  anchorId: string;
  desktopOnly?: true;
}

export const SETTINGS_SEARCH_INDEX: readonly SearchEntry[] = [];
