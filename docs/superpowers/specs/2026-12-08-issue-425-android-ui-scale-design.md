# AndroidでUIスケールを使えるようにする(Issue #425)

## 背景

#40 のUIスケール(`UiPrefs.ui_scale`、50〜200%)は、Tauri の `Webview::set_zoom`(PR #424)で実装した。この API は Android 非対応のため、Android では設定項目を隠し、`setZoom` も呼んでいない。Android でも表示の大きさを変えられるようにする。

Issue 本文の第一案は `<html>` への CSS `zoom` だったが、実測で採れないと分かった(「調査結果」)。代わりに、**メタビューポートでレイアウトビューポートごと拡縮する方式**を採る。

## 調査結果(根拠)

2026-12-08 に、Android エミュレーター(x86_64)とホストの Chromium で測った。使い捨てのプロトタイプで、製品コードは変えていない。

| 環境 | WebView / Chromium の版 | `zoom` の実装 |
|---|---|---|
| API 34 エミュレーター | 113 | 旧実装(Chrome 128 より前) |
| API 36 エミュレーター | 133.0.6943.137 | 標準化後 |
| ホストのヘッドレス Chromium | 158 | 標準化後(CSS `zoom` の座標モデルだけ参考) |

実機(Pixel 8 Pro)は未確認。

### CSS `zoom`(採らない)

- 標準化後(133 / 158): `getBoundingClientRect` が拡縮後の値を返すのに、`position: fixed` の `left/top` は再度拡縮される。1.5 倍で、gbcr の値をそのまま `fixed` に使うパターンが約 231px ずれる(150→225、454→681)。アプリはこのパターンを 15 ファイルほどで使っている(`NoteCard`、`NoteMenu`、`Column`、`ComposeBar`、`AppMenu` など)。
- 旧実装(113): 座標は一致するが、`100vh` が拡縮後にさらに 1.5 倍になり、画面下端のステータスバーが画面外に出る(`scrollH` 1263)。`100vh` のはみ出しは標準化後も同じ。
- WebView の版によって座標の意味が変わるため、版ごとの分岐が要る。

### アプリ単位の `densityDpi` 上書き(採らない)

`MainActivity.attachBaseContext` で `Configuration.densityDpi` を上書きしても、WebView の `devicePixelRatio` は 2.625 のまま変わらなかった(上書きのログは出ている)。Chromium の WebView は Activity のリソースではなくディスプレイ自体の密度を読むと見られる。

### OS 全体の設定(アプリからは使えない)

- 密度(`adb shell wm density`): 0.6〜2.0 倍の全域で座標、`100vh`、はみ出し、`--keyboard-inset` がすべて一貫する。これは OS の「表示サイズ」そのもの。
- フォントサイズ(1.3 倍): 文字だけが拡大される(`font-size: 16px` が 20.8px)。箱と `innerWidth` は変わらない。Issue 本文の「OS 任せ」案は、UI 全体の拡大にならない。

### メタビューポート(採る)

`<meta name="viewport">` の `width` を `基準幅 / 倍率`、`initial-scale` / `minimum-scale` / `maximum-scale` を倍率にして動的に書き換えた。実際のビューポートの拡縮なので、座標系が一貫する。

| 条件 | 結果 |
|---|---|
| `useWideViewPort = false`(wry の既定) | 拡大(1.5、2.0)は効く。**縮小(0.6、0.8)は効かない**(`innerWidth` が 412 のまま)。 |
| `useWideViewPort = true`(WebView 133) | 0.6 / 0.8 / 1.0 / 1.5 / 2.0 の全部で、`innerWidth` は 687 / 515 / 412 / 274 / 206、`100vh` = `innerHeight`、gbcr を `fixed` に使うパターンが一致、横にはみ出さない。 |

拡大側は WebView 113 と 133 の両方で確認した。縮小側は 133 だけ。100%(メタを書き換えない)の状態は、`useWideViewPort = true` でも `false` でも測定値が変わらなかった。

実アプリ(WebView 133、倍率 1.5)では、ノートの「…」メニューが本物のタップでボタンの真下に正しく出た。

### 補正が要る値

倍率が 1 でないと、ネイティブが `density` だけで割る値は CSS px とずれる。

- `--keyboard-inset`: 倍率 1.5 で、実際の重なり約 225 に対して 336.4px になった(`MainActivity.kt:98` が `density` だけで割るため)。生の px(883)を `density × visualViewport.scale` で割ると **224.2px** になり、実測と一致した。
- セーフエリア: Kotlin が渡した生の px(上 74px、下 63px)を同じ式で換算すると、倍率ごとに正しい CSS px になった(上: 0.8 倍で 35.2、1.0 倍で 28.2、1.5 倍で 18.8)。

### 観測したが未解決の点

`env(safe-area-inset-*)` の挙動が一定しなかった。最初の実験(viewport 1.5)では上部に余白の帯が出ていたが、その後のセッションでは元の APK でも `env()` が 0 で、ステータスバーがタブバーに重なった。原因は未特定。**倍率が 100% のときはこの値に触らない**設計で、リスクを避ける。

## 決定事項と前提

- 対象は Android のみ。デスクトップの `setZoom` 経路は変えない。iOS はビルドしておらず対象外で、`applyUiScale` は何もしない。
- 方式は、メタビューポート + `WebView.settings.useWideViewPort = true`。
- スライダーの範囲と刻みは #40 と共通(50〜200%、5 刻み)。測定したのは 0.6〜2.0 倍で、**0.5 倍は未測定**。実装時に測り、崩れたら Android だけ下限を 60% に引き上げる。判断基準は、ノート、メニュー、投稿欄、設定画面が横にはみ出さず、操作できること。
- 倍率が 100% のときは、メタビューポートも `--safe-*` も書き換えない。使わない人への影響をゼロにする。
- 倍率が 100% 以外のときは、`minimum-scale` / `maximum-scale` を倍率に固定する。幾何を一貫させるため、この間はピンチ操作でページの倍率を変えられない。
- `UiPrefs.ui_scale` の保存形式、Rust 側の処理、`tauri-specta` のバインディングの型は変えない(`ui_scale` の doc コメントだけ、Android 対応に合わせて変えた。バインディングのコメントは同じ文面に手で揃えた)。
- 設定のエクスポート/インポートは現状のまま(`ui_scale` はエクスポートされ、インポートで端末に入る)。デスクトップの 150% が Android に入る場合がある。端末固有として扱うかは別 Issue の候補とし、ここでは変えない。

## 検討した案

- **CSS `zoom`(Issue 第一案)**: WebView の版で座標の意味が変わり、`100vh` もはみ出すため不採用。
- **アプリ単位の `densityDpi` 上書き**: WebView が追従しないため不採用。
- **OS の「表示サイズ」「フォントサイズ」に任せる**: アプリからは変えられず、フォントサイズは文字だけのため不採用。
- **ルートの `font-size`(rem)だけを変える**: px 指定の余白・アイコンが追従しないため不採用。
- **`WebView.setInitialScale` / `setTextZoom`**: 前者は未検証。後者は文字だけ。今回は評価していない。

## 設計

### 全体像

1. フロント: 倍率に応じてメタビューポートを書き換える(`lib/uiScale.ts`)。
2. ネイティブ: WebView で `useWideViewPort` を有効にし、キーボードとセーフエリアの**生の px** を渡す(`MainActivity.kt`)。
3. フロント: 生の px を `density × visualViewport.scale` で割って CSS px にし、`--keyboard-inset` と `--safe-*` を設定する(`lib/nativeInsets.ts`)。消費側(`Modal`、`SaveBar`、`popoverPosition.ts` など)は変えない。

### フロント

**`lib/platform.ts`**: `isAndroidPlatform`(`current === "android"`)を足す。

**`lib/uiScale.ts`**

- 純関数 `viewportContentFor(scale, baseWidth)` を足す。`s = normalizeUiScale(scale) / 100` として、`width=<round(baseWidth / s)>, initial-scale=<s>, minimum-scale=<s>, maximum-scale=<s>, viewport-fit=cover` を返す。`viewport-fit=cover` は元のメタと同じ。
- `applyUiScale` を分岐させる。
  - デスクトップ: 今のまま `setZoom`。
  - Android: メタビューポートを書き換える。一度も 100% 以外を適用していなければ、倍率が 100% のときはメタに触らない。100% 以外を適用したあとで 100% に戻すときは、最初に保存しておいた元の `content` に `minimum-scale=1, maximum-scale=1` を足して書く。
    - 当初は元の `content` へそのまま戻す設計だったが、実機(Pixel 8 Pro、WebView 158)で不具合が出た: 100% 以外で起動 → 100% に戻して保存 → 設定を閉じる(履歴を戻る)と、`visualViewport.scale` が起動時の倍率(1.5)に戻り、拡大されたまま残る。保存直後は 1.0 で、戻った直後の `resize` で 1.5 になる。起動時の倍率が復元される内部の経路は特定していないが、倍率を固定した `content` なら打ち消される(実機で確認)。`history.scrollRestoration = "manual"` では防げなかった。
  - それ以外(iOS など): 何もしない。
- 基準幅(100% 時のレイアウト幅)は `Math.round(visualViewport.width * visualViewport.scale)` で求める。分割表示や折りたたみで WebView の幅が変わっても追従できる。`visualViewport` の `resize` で再計算し、同じ値なら書き換えない(再入を防ぐ)。回転後の収束は実装時に確認する。
- `visualViewport` が無い、またはメタ要素が無いときは、何も書き換えずに例外を投げる(`applyUiScale` の既存の約束。`store` の `#applyUiScale` が警告ログに出す)。
- `UI_SCALE_*` の定数、`normalizeUiScale`、`snapUiScaleToStep` は変えない。

**`lib/nativeInsets.ts`(新規)**

- `applyNativeInsets(raw)` を足す。`raw = { keyboard, top, right, bottom, left, density }`(すべて端末の生の px、`density` は `displayMetrics.density`)。
- 換算は `css = px / (density * visualViewport.scale)`。
- `--keyboard-inset` は常に設定する。倍率が 1(`|scale − 1| < 0.005`)のときは今と同じ値になる。
- `--safe-top` / `--safe-right` / `--safe-bottom` / `--safe-left` は、倍率が 1 でないときだけインラインで上書きする。倍率が 1 に戻ったら `removeProperty` で外し、`app.css` の `env(safe-area-inset-*)` に任せる。
- 最後に受け取った生の値を保持し、`visualViewport` の `resize` で再計算する(倍率の変更を反映するため)。
- `main.ts` で `window.__tsumugiNativeInsets = applyNativeInsets` を登録する。初期値 `window.__tsumugiNativeInsetsInitial` があれば、登録時に一度適用する。`isFramed()` のときは登録しない(アプリの起動を `isFramed()` の確認の後ろに置く既存の方針に合わせる)。

**`ui/settings/AppearanceSection.svelte`**: `{#if !isMobilePlatform}` を `{#if !isIosPlatform}` に変える(iOS では効かないので出さない。`searchIndex.ts` の `notIos` と対)。「カラム数が減る」の説明文はデスクトップだけに残す。**ピンチ操作の説明は書かない**: Android の WebView は `setBuiltInZoomControls` が既定で false のため、100% でもピンチ拡大が元から効かない可能性が高く(公式ドキュメントの既定値による推測で、未実測)、「100%以外の間はできない」と書くと「100% ならできる」と誤解させる。

**`ui/settings/searchIndex.ts`**: 「UIスケール」から `desktopOnly: true` を外す。

**`lib/store.svelte.ts`**: `#applyUiScale` のコメントを「WebView のズーム」から、プラットフォームごとの反映に改める。ロジックは変えない。

### ネイティブ(`MainActivity.kt`)

- `onWebViewCreate` で `webView.settings.useWideViewPort = true` にする。
- インセットの受け渡しを、CSS px への換算から生の px の通知に変える。
  - 通知する値: キーボードの重なり(今の計算を流用)、`systemBars | displayCutout` が WebView と重なる量(上下左右。インセットの値そのままではなく、WebView の枠との重なり。エッジ・ツー・エッジでない端末(API 34 の実測)では WebView が既にバーの外側にあり、インセットをそのまま渡すと 150% で不要な空白帯が出たため、実装時に変更した)、`displayMetrics.density`。WebView の配置が変わったとき(レイアウト後・回転)にも計算し直す。
  - 通知の経路は 2 本。
    1. 変化のたびの `evaluateJavascript("window.__tsumugiNativeInsets && window.__tsumugiNativeInsets({...})")`。
    2. ページの読み込みごとに先に効く初期値。`androidx.webkit` の `WebViewCompat.addDocumentStartJavaScript` で `window.__tsumugiNativeInsetsInitial = {...}` を登録し、値が変わるたびに登録し直す。許可するオリジンはアプリのオリジン(本番は `http://tauri.localhost`、`cargo tauri dev` では `devUrl`)に限る。`androidx.webkit:1.14.0` は既に依存にある。
- **`addJavascriptInterface` は使わない。** 埋め込み iframe(URL プレビューのプレイヤーなど)を含む全フレームに橋渡しを露出するため(Android の WebView に外部ページが載る問題は Issue #660 を参照)。
- `WebViewFeature.DOCUMENT_START_SCRIPT` に非対応の WebView では、`evaluateJavascript` の通知だけにする。この場合、倍率が 100% 以外のときのセーフエリアは、起動直後から次のインセット変化まで 0 になりうる。対象は 2020 年以前の WebView で、許容する。
- `lastKeyboardInsetCssPx` による重複除去は、生の値の組を比較するものに置き換える。ページの再読み込みでの再送は、上の初期値の経路が担う。

### 起動時のちらつき

保存値は設定の読み込み後に適用するため、一瞬 100% で描画されてから切り替わる。デスクトップのテーマ・フォントと同じで、許容する。

### リアクション(絵文字)ピッカーの位置

実機の確認で、`ReactionPicker` が画面外にはみ出ることが分かった。実寸は 300px 幅なのに `NoteCard` が 260px として位置を決めていた(UIスケール以前からのずれ。狭い幅で表面化する)。`ComposeBar` も幅 308px 未満で左端が負になる。

- `lib/popoverPosition.ts` の純関数 `placeReactionPicker(anchor, align, gap)` に位置の計算を寄せ、両方が使う。
- `ReactionPicker` に `max-w-[calc(100vw-16px)]` を付ける。
- ステータスバー(`--safe-top`)、ナビゲーションバー(`--safe-bottom`)、キーボード(`--keyboard-inset`)に重ならない範囲に置き、空きが 380px に満たなければ高さを `--picker-max-h` で縮めて一覧をスクロールさせる。下限は 160px(それより狭い画面では重なる)。
- 開いた後にキーボードが出る(検索欄をタップする)ので、`<html>` の inline style の変化を監視して置き直す(`watchInsets`)。

### 触らないもの

`app.css` の `#app { height: 100vh }` はそのまま(レイアウトビューポートに従うため一貫する)。`app.css` の `--safe-*` / `--keyboard-inset` の定義は残し、コメントだけ更新する。レスポンシブのブレークポイント(`@media` の幅条件や Tailwind の `sm:` など)は使われておらず、モバイルとデスクトップの切り替えは `isMobilePlatform` なので、縮小してもレイアウトは切り替わらない。

## テスト

### 自動テスト(Vitest)

- `viewportContentFor`: 0.5 / 0.6 / 1.0 / 1.5 / 2.0 の `width` と `scale` の値、基準幅が変わったときの `width`。
- `applyUiScale`:
  - Android: メタを書き換える、100% で元に戻す、`setZoom` を呼ばない。
  - デスクトップ: `setZoom` を呼び、メタに触らない(今のテスト)。
  - iOS: 何もしない。
  - メタ要素が無い・`visualViewport` が無いとき、何も書き換えずに例外を投げる(警告ログは `store` が出す)。
- `applyNativeInsets`:
  - 倍率 1 / 1.5 / 0.8 の換算(生の px 883・density 2.625 → 1.5 倍で約 224.2px)。
  - `--safe-*` は倍率が 1 でないときだけ設定され、1 に戻ると外れる。
  - `visualViewport` の `resize` で再計算される。
  - 初期値の取り込み。
- `Settings.search.mobile.test.ts`: 「モバイルに無い MCP と UIスケール(desktopOnly)」を、MCP だけを対象にするよう直す。UIスケールがモバイルの検索結果に出て、DOM にもあること。
- `AppearanceSection` のテスト: モバイルでもスライダーが描画される。

### ビルド

Kotlin の変更は、CI の `android-build` ジョブでコンパイルを確認する(Kotlin の単体テストの仕組みは無い)。

### 手動検証(Android エミュレーター)

モバイルの E2E が無いため、実際の画面で確認する。ビルドは単独で先に行い、エミュレーターはメモリの上限を付けて起動する(同時に動かすとメモリ不足で落ちる)。WebView の中は、リモートデバッグ(CDP)で測る。API 36(WebView 133)で全項目、API 34(WebView 113)で拡大側を確認する。

| 項目 | 倍率 |
|---|---|
| ホーム画面(カラム、下端のステータスバー、FAB) | 50 / 60 / 80 / 100 / 150 / 200 |
| ノートの「…」メニュー、リアクションピッカー、アカウント選択、メニュー類の位置 | 60 / 150 / 200 |
| 投稿欄とキーボード(`--keyboard-inset` が実際の重なりと一致、フォーカスした欄が見える) | 60 / 150 / 200 |
| 設定画面と `SaveBar`(キーボード表示中を含む) | 60 / 150 / 200 |
| プロフィール(全画面)、メディアビューア | 150 |
| 横スワイプの Scroll Snap(カラムの切り替え) | 60 / 150 |
| 画面の回転(基準幅の再計算) | 80 / 150 |
| 倍率を 150 → 100 に戻したとき、メタと `--safe-*` が元に戻る | — |
| 100% のときの挙動が、変更前と同じ(`useWideViewPort` の影響: ダブルタップ、ピンチ) | 100 |

実機(Pixel 8 Pro)での確認は、利用者の承認を取ってから行う。確認する内容は、WebView の版、100% のときの `env(safe-area-inset-*)` と Kotlin のインセットの一致、手動検証の主要項目。

## ドキュメント

- `docs/guide/user-guide.md`: UIスケールの説明の「デスクトップ版のみ」を、「iOS版では使えません」に改める(ピンチ操作の説明は上の理由で書かない)。
- `CLAUDE.md`: Android の節にある `--keyboard-inset` の説明を、「ネイティブが生の px を渡し、フロントの `lib/nativeInsets.ts` が CSS px にする」に直す。`--safe-*` の上書きと `useWideViewPort` も 1 行書く。
- `lib/uiScale.ts` の先頭コメント(「モバイルでは何もしない」)を直す。

## 影響範囲

- `frontend/src/lib/platform.ts`、`lib/uiScale.ts`、`lib/nativeInsets.ts`(新規)、`lib/store.svelte.ts`(コメント)、`main.ts`
- `frontend/src/ui/settings/AppearanceSection.svelte`、`ui/settings/searchIndex.ts`
- 上記のテスト(`uiScale.test.ts`、`nativeInsets.test.ts`(新規)、`Settings.search.mobile.test.ts`、`AppearanceSection` 関連)
- `src-tauri/gen/android/app/src/main/java/com/onodai/tsumugi/MainActivity.kt`
- `docs/guide/user-guide.md`、`CLAUDE.md`

Rust(`src-tauri/src`)、`tauri-specta` のバインディング、`capabilities` は変えない。

## 未確認事項とリスク

- **実機未確認**: Pixel 8 Pro の WebView の版、`env(safe-area-inset-*)` の実値、タッチ操作を確認していない。
- **`env()` の不一致**: エミュレーターで、セッションによって `env(safe-area-inset-top)` が非 0 になったり 0 になったりした(原因未特定)。倍率が 100% のときに触らない設計で避けているが、実機で 100% の `env()` と Kotlin のインセットが一致するかを確認する。
- **0.5 倍は未測定**(測ったのは 0.6〜2.0)。下限の引き上げ(60%)を実装時の判断にしてある。
- **縮小側の測定は WebView 133 のみ**。113 では拡大側だけ測った。
- **`useWideViewPort = true` が 100% のほかの挙動に与える影響**(ダブルタップズーム、ピンチ、オーバービュー表示)は、測定値(`innerWidth` など)が変わらないことしか確認していない。
- **回転・分割表示・折りたたみ**: 基準幅 `visualViewport.width × visualViewport.scale` の再計算は、設計上は追従するが、実測していない。
- **`addDocumentStartJavaScript` のオリジン指定**: 本番(`http://tauri.localhost`)と `cargo tauri dev` の `devUrl` で、許可の指定が一致するかを実装時に確認する。
- **未検証の画面**: リアクションピッカー、横スワイプの Scroll Snap、メディアビューア、設定画面の `SaveBar`(キーボード表示中)は、実アプリで見ていない。手動検証の表に入れてある。
- **設定のインポート**: デスクトップの倍率が端末に入る(「決定事項」参照)。
