// UI全体のスケール（Issue #40, #425）。
// デスクトップ: Tauri の Webview::set_zoom（ブラウザのズームと同じ仕組み）で、文字・余白・アイコン・画像をまとめて拡縮する。
// Android: set_zoom は非対応で、CSS zoom は WebView の版で座標の意味が変わる。代わりにメタビューポートの
//   width / initial-scale を書き換え、レイアウトビューポートごと拡縮する（座標・100vh・innerWidth が一貫する）。
//   設計は docs/superpowers/specs/2026-12-08-issue-425-android-ui-scale-design.md。
// iOS: 何もしない。
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { isAndroidPlatform, isMobilePlatform } from "./platform";
import { t } from "./i18n";

export const UI_SCALE_MIN = 50;
export const UI_SCALE_MAX = 200;
export const UI_SCALE_DEFAULT = 100;
export const UI_SCALE_STEP = 5;

/// 保存値を適用可能な整数%（50〜200）にする。壊れた値（null/NaN/Infinity）は既定の100に倒す。
export function normalizeUiScale(value: number | null | undefined): number {
  if (value == null || !Number.isFinite(value)) return UI_SCALE_DEFAULT;
  return Math.min(UI_SCALE_MAX, Math.max(UI_SCALE_MIN, Math.round(value)));
}

/// 設定画面のスライダー用。正規化したうえで、スライダーの刻み(UI_SCALE_STEP)の最寄りに丸める。
/// 手編集などで刻みに乗らない値が保存されていても、ラベルとつまみの位置が食い違わないようにする。
export function snapUiScaleToStep(value: number | null | undefined): number {
  return Math.round(normalizeUiScale(value) / UI_SCALE_STEP) * UI_SCALE_STEP;
}

/// Android のメタビューポートの content。`baseWidth` は倍率100%のときのレイアウト幅(CSS px)。
/// 幅を「基準幅÷倍率」にし、倍率を固定する(ピンチ操作で倍率を変えられなくして、座標系を一貫させる)。
export function viewportContentFor(scale: number | null | undefined, baseWidth: number): string {
  const s = normalizeUiScale(scale) / 100;
  const width = Math.round(baseWidth / s);
  return `width=${width}, initial-scale=${s}, minimum-scale=${s}, maximum-scale=${s}, viewport-fit=cover`;
}

// --- Android: メタビューポートの反映 ---

/// 最初に適用したときのメタの content。100% に戻すときの土台にする。
let originalViewportContent: string | null = null;
let androidScale = UI_SCALE_DEFAULT;
/// 直前に書き込んだ倍率と基準幅。基準幅は丸めで ±1 揺れるので、この範囲の変化では書き直さない
/// (書き直すと resize が飛び、無限に繰り返すため)。100% のとき(元のまま)は null。
let applied: { scale: number; base: number } | null = null;
let listening = false;

function syncAndroidViewport(): void {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="viewport"]');
  if (!meta) throw new Error(t("lib_ui_scale_no_meta"));
  const vv = window.visualViewport;
  if (!vv) throw new Error(t("lib_ui_scale_no_visual_viewport"));
  originalViewportContent ??= meta.content;

  if (androidScale === UI_SCALE_DEFAULT) {
    if (applied) {
      // 元の content だけだと倍率が固定されず、設定画面を閉じる(履歴を戻る)ときに WebView が前の倍率を
      // 復元して、拡大されたまま残る(Pixel 8 Pro で、100%以外で起動して100%に戻すと再現)。倍率1に固定する。
      // 一度も100%以外を適用していないページは、元のまま触らない。
      meta.content = `${originalViewportContent}, minimum-scale=1, maximum-scale=1`;
      applied = null;
    }
    return;
  }
  // 現在の倍率に関係なく100%時の幅を得られる(分割表示・回転・折りたたみにも追従する)。
  const base = Math.round(vv.width * vv.scale);
  if (!(base > 0)) return;
  if (applied && applied.scale === androidScale && Math.abs(applied.base - base) <= 1) return;
  meta.content = viewportContentFor(androidScale, base);
  applied = { scale: androidScale, base };
}

function onViewportResize(): void {
  try {
    syncAndroidViewport();
  } catch {
    // 起動時の適用で、同じ理由の失敗を呼び出し側が警告ログに出している。
  }
}

function applyAndroidViewport(scale: number): void {
  androidScale = scale;
  syncAndroidViewport();
  if (!listening) {
    window.visualViewport?.addEventListener("resize", onViewportResize);
    listening = true;
  }
}

/// UIスケールを反映する。失敗（未対応環境・IPCエラー・メタタグなし）は投げるので、呼び出し側でログする。
export async function applyUiScale(value: number | null | undefined): Promise<void> {
  const normalized = normalizeUiScale(value);
  if (isAndroidPlatform) {
    applyAndroidViewport(normalized);
    return;
  }
  if (isMobilePlatform) return; // iOS など。対象外。
  await getCurrentWebview().setZoom(normalized / 100);
}
