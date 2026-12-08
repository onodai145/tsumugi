// ネイティブ(Android の MainActivity.kt)が渡す、キーボードとセーフエリアの「端末の生の px」を、
// 現在のページの倍率に合わせた CSS px にして CSS 変数へ反映する(Issue #425)。
//
// UIスケールをメタビューポートで実現するため、1 CSS px = density × visualViewport.scale 端末 px になる。
// ネイティブが density だけで割って渡すと、倍率が 1 でないとずれる。そこで換算はこちらで行う。
// 消費側(Modal / SaveBar / popoverPosition など)は、これまでどおり --keyboard-inset と --safe-* を読むだけでよい。

export type NativeInsets = {
  keyboard: number;
  top: number;
  right: number;
  bottom: number;
  left: number;
  density: number;
};

declare global {
  interface Window {
    /// ネイティブが変化のたびに呼ぶ。
    __tsumugiNativeInsets?: (raw: unknown) => void;
    /// ネイティブが document-start で設定する、ページ読み込み直後の初期値。
    __tsumugiNativeInsetsInitial?: unknown;
  }
}

/// 倍率が 1 とみなせる許容差。
const SCALE_EPSILON = 0.005;

const SAFE_PROPS = [
  ["--safe-top", "top"],
  ["--safe-right", "right"],
  ["--safe-bottom", "bottom"],
  ["--safe-left", "left"],
] as const;

/// 最後に受け取った有効な生の値。倍率の変化(resize)で再計算するために持つ。
let last: NativeInsets | null = null;
let listening = false;

function isNativeInsets(v: unknown): v is NativeInsets {
  if (typeof v !== "object" || v === null) return false;
  const o = v as Record<string, unknown>;
  const finite = (x: unknown): x is number => typeof x === "number" && Number.isFinite(x);
  return (
    finite(o.keyboard) &&
    finite(o.top) &&
    finite(o.right) &&
    finite(o.bottom) &&
    finite(o.left) &&
    finite(o.density) &&
    o.density > 0
  );
}

function render(): void {
  if (!last) return;
  const scale = window.visualViewport?.scale ?? 1;
  const divisor = last.density * scale;
  if (!(divisor > 0)) return;
  const css = (px: number) => `${(px / divisor).toFixed(1)}px`;
  const style = document.documentElement.style;
  style.setProperty("--keyboard-inset", css(last.keyboard));
  if (Math.abs(scale - 1) < SCALE_EPSILON) {
    // 倍率が 1 のときは、app.css の env(safe-area-inset-*) に任せる(使わない人への影響を残さない)。
    for (const [name] of SAFE_PROPS) style.removeProperty(name);
  } else {
    for (const [name, key] of SAFE_PROPS) style.setProperty(name, css(last[key]));
  }
}

/// ネイティブから受け取った生の値を反映する。不正な値は無視し、直前の値を保つ。
export function applyNativeInsets(raw: unknown): void {
  if (!isNativeInsets(raw)) return;
  last = raw;
  render();
  if (!listening) {
    window.visualViewport?.addEventListener("resize", render);
    listening = true;
  }
}

/// ネイティブが呼ぶ口を window に登録し、document-start で渡された初期値があれば反映する。
export function installNativeInsets(): void {
  window.__tsumugiNativeInsets = applyNativeInsets;
  if (window.__tsumugiNativeInsetsInitial !== undefined) applyNativeInsets(window.__tsumugiNativeInsetsInitial);
}
