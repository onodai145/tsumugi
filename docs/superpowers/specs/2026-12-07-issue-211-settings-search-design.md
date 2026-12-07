# 設定画面の検索機能 設計 (Issue #211)

親: #112「UIがダサい」。#208(PR #210)でセクション分割は済んでおり、`AppearanceSection` / `BackgroundSection` が存在することを前提にする。

Issue #211 本文の設計(静的インデックス + アンカー検証テスト)を土台にし、本文が触れていない点を補う。本文からの変更点は §7 にまとめる。

## 1. 目的とスコープ

設定項目が多いセクション(外観・背景・レイアウトなど)で、個別の項目へ素早く移動できるようにする。

含む:
- 左ナビ上部の検索欄と、`セクション名 > 項目名` の候補一覧
- 候補選択でセクション切替 → 項目へスクロール → 着地点の強調
- インデックスの取りこぼしを検出するテスト
- モバイルUI(#450 のタブ帯)での検索

含まない:
- `DataSection` の「動作ログをファイルに残す」「起動時のギャップ埋め」の分類ズレ(#212)
- 設定値そのものの検索(項目名だけが対象)
- あいまい検索・読み仮名・同義語(§4 の正規化だけ)

## 2. データ構造

`frontend/src/ui/settings/sections.ts`(新規)にセクションの定義を移す。`Settings.svelte` にある `type Section` とナビの `label` の対応を、検索インデックスと共有するため。

```ts
export type SectionId = "accounts" | "layout" | ... | "developer";
export const SECTION_LABELS: Record<SectionId, string> = { accounts: "アカウント", ... };
```

`Settings.svelte` の `nav` は、表示条件(`isMobilePlatform` / `developerOptionsEnabled`)はそのまま、ラベルを `SECTION_LABELS` から引く。

`frontend/src/ui/settings/searchIndex.ts`(新規):

```ts
export interface SearchEntry {
  section: SectionId;
  fieldLabel: string;
  anchorId: string; // "field-<section>-<name>"
}
export const SETTINGS_SEARCH_INDEX: readonly SearchEntry[] = [ ... ];
```

- 手書きの静的配列。DOM 走査は採らない(表示中のセクションしか見えないため)。
- 条件付きで表示される項目(例:「基準点」は背景画像を設定したときだけ表示)は、常に DOM にある親項目と同じ `anchorId` に寄せる。検索結果には出し、ジャンプ先は必ず存在する要素にする。
- 検索結果のセクション名は `SECTION_LABELS[section]` から引く(Issue 本文の `sectionLabel` は持たない。§7)。
- `DataSection` と `CacheBackendSettings` はどちらも `data` タブに載るので、どちらの項目も `section: "data"`。
- 表示されないタブ(デスクトップでの `mobile`、モバイルでの `mcp`、開発者オプション未解除の `developer`)の項目は、検索時に `nav` にあるセクションだけに絞る。

## 3. アンカー

各項目の外側の要素(`<label>` 全体・チェックボックスの行・見出し+入力のかたまり)に `id="field-<section>-<name>"` を付ける。入力要素そのものではなく外側に付ける(強調の枠が見出しも含めて囲えるため)。既存の `id`(`SpeechSection` などの `for` 用)は変えない。

`scroll-margin` はスクロール先がモーダルの端に張り付かないよう、スクロール時の `block: "center"` に任せる(追加しない)。

## 4. 検索の挙動

- 入力は `セクション名 + 項目名` に対する部分一致。大文字小文字と全角半角(NFKC 正規化)を区別しない。空白で区切った複数語は AND。
- 結果は、インデックスの並び(= ナビの並び、セクション内は画面上の並び)のまま。スコア順にはしない。
- マッチなしは「見つかりませんでした」。
- 結果が多いときはナビの領域内でスクロール(件数は切らない)。

## 5. UI

### デスクトップ(左ナビ `w-40`)
- ナビの最上部に検索入力(`type="text"` に `aria-label="設定を検索"`)。`type="search"` は WebKitGTK の独自装飾が出うるので避ける(未計測)。
- 入力があるあいだ、ナビのボタンの代わりに候補を表示する(Issue 本文どおり)。入力が空に戻れば通常のナビに戻る。
- キーボード: ↓↑ で候補の移動、Enter で確定、Escape で入力を空にする。`aria-activedescendant` で選択中の候補を伝える。
- 幅が狭いので、候補は2行(上: 項目名、下: 小さくセクション名)で、`セクション名 > 項目名` の情報を保つ。

### モバイル(横スクロールのタブ帯、#450)
Issue 本文は左ナビだけを想定している。モバイルは、タブ帯の上に検索入力の行を置き(同じ sticky ヘッダーに含める)、入力があるあいだは**本文の位置**に候補一覧を出す(タブ帯は触らない)。選択すると候補を閉じ、該当セクションの項目へスクロールする。

### 選択時の動作(共通)
1. `active = entry.section`
2. `await tick()`
3. `document.getElementById(entry.anchorId)` を取り、あれば `scrollIntoView({ behavior, block: "center" })`(`prefers-reduced-motion` のときは `behavior: "auto"`)
4. 着地点に強調のクラスを約 1.5 秒付けてから外す。強調はアウトラインの色の変化のみ(`prefers-reduced-motion` のときもアウトラインは出す。動きがないため)。
5. 検索入力を空に戻す(通常のナビに戻り、選んだセクションが選択状態で見える)。

`getElementById` はモーダル内で一意なら十分(設定は同時に1つしか開かない)。要素が見つからなければ、セクションの切替だけを行う(テストが落ちる状態なので通常は起きない)。

スタイルは `docs/design/style-guide.md` の角丸・フォントサイズ・focus-visible の目盛りに従う。着手時に読み直し、一回限りの値を作らない。

## 6. メンテナンス漏れ対策(テスト)

`frontend/src/ui/Settings.search.test.ts`(新規):

1. 全セクションを(既定の状態で)描画し、インデックスの各 `anchorId` が DOM にあること。
2. 逆方向: 描画した DOM にある `id` が `field-` で始まる要素は、すべてインデックスに登録されていること(アンカーを足してインデックスを忘れた場合)。
3. `anchorId` の重複がないこと、`section` が `SECTION_LABELS` にあること。
4. 検索の純粋関数(正規化・AND 検索・セクションの絞り込み)の単体テスト。
5. `Settings` を描画して、入力 → 候補の表示 → 選択 → `active` が切り替わり、`scrollIntoView` が対象の要素で呼ばれること(jsdom には `scrollIntoView` が無いのでスタブ)。デスクトップとモバイル(`Settings.mobile.test.ts` のモックを踏襲)の両方。

**このテストで防げないこと**: 新しい項目に**アンカーもインデックスも足さなかった**場合は検出できない(DOM 上に目印が無いため)。これは残るリスクで、次で下げる。
- 設定項目を足すときの手順を `frontend/src/ui/settings/searchIndex.ts` の先頭コメントに書く。
- CLAUDE.md の frontend の節に1行で書く(新規のセクション・項目はインデックスに足す)。
- 各セクションが少なくとも 1 件はインデックスを持つことをテストする(セクションごと抜ける事故を検出)。

セクションの描画に必要なモック(`@tauri-apps/*`、`invoke`)は、既存の `Settings.test.ts` を踏襲する。外部に依存して描画できないセクションがあれば、そのセクションだけテスト側でモックを足す(インデックスの対象は外さない)。

## 7. Issue 本文からの変更点

| 本文 | この設計 | 理由 |
|---|---|---|
| `SearchEntry.sectionLabel` を持つ | 持たない。`SECTION_LABELS` から引く | ナビのラベルとの二重管理を避ける(片方だけ直す事故) |
| `SectionId` を使う | `sections.ts` に新設して `Settings.svelte` の `Section` 型を移す | 実際には `SectionId` は存在せず、`Settings.svelte` 内のローカル型だった |
| 左ナビのみ | モバイルのタブ帯にも検索を置く | #450 でモバイルUIは別レイアウト。無いとスマホで機能が欠ける |
| 候補は `セクション名 > フィールド名` の1行 | 幅 `w-40` に収まるよう2行(項目名 / セクション名) | 1行だと長い項目名が切れる |
| 選択後の検索欄の扱い | 空に戻す | 選んだセクションをナビで確認できる |
| 非表示タブ | 検索結果から外す | 出せないタブへ飛ぶと何も起きない |

## 8. 検証

- `cd frontend && pnpm check && pnpm lint && pnpm test`
- 実画面の確認(Xvfb。Wayland の環境変数は外す)で、デスクトップ幅とモバイルUI(`uiMode` をモバイルに)の両方を見る: 入力 → 候補 → 選択 → スクロールと強調、Escape、空に戻す、マッチなし、条件付き項目(基準点)への着地、日本語入力中(IME の変換確定前に候補が走らないかは未確認で、実機で見る)。
- レビュー通過や単体テストの成功は、実画面の確認の代わりにしない。

## 9. 作業の順序

1. `sections.ts` を切り出す(挙動変更なし。既存テストが通ること)
2. 検索の純粋関数とそのテスト
3. 各セクションにアンカーを付け、インデックスを書く(セクションごとにテストで確認)
4. `Settings.svelte` に UI(デスクトップ → モバイル)
5. ユーザーガイド(`docs/guide/user-guide.md`)の設定の節に1段落、CLAUDE.md に1行
