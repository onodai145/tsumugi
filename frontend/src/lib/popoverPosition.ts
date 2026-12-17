// fixed 配置のポップオーバー(メニュー・補完候補)を、アンカーの下/上のどちらに出すかを決める。
//
// モバイルの投稿画面ではボタン群が画面下端(ソフトキーボードの直上)に並ぶため、メニューを
// 下向きに出すと画面外やキーボードの裏に隠れる。WebView はキーボードで縮まないので
// window.innerHeight だけでは足りず、ネイティブの値から lib/nativeInsets.ts が設定する --keyboard-inset を引いた値を
// 「見える領域の下端」として使う(Issue: モバイル投稿画面のキーボード対応)。

export type VerticalPlacement = { top: number; bottom?: undefined } | { bottom: number; top?: undefined };

/// ソフトキーボードが WebView 下端を覆っている高さ(CSS px)。lib/nativeInsets.ts が --keyboard-inset に設定する(Android)。
export function keyboardInset(): number {
  return parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--keyboard-inset")) || 0;
}

/// キーボードに隠れない領域の下端(viewport 座標)。
export function visibleBottom(): number {
  return window.innerHeight - keyboardInset();
}

/// アンカーの下に出すか上に出すかを決める。下に収まる、または下の方が広ければ下。
/// 上に出すときは `bottom`(viewport 下端からの距離)で指定するため、メニューの高さが
/// 見積もりと違っても、アンカーの直上に貼り付く。
export function placeVertically(
  anchor: { top: number; bottom: number },
  menuHeight: number,
  gap = 4,
): VerticalPlacement {
  const spaceBelow = visibleBottom() - anchor.bottom;
  const spaceAbove = anchor.top;
  if (spaceBelow >= menuHeight + gap * 2 || spaceBelow >= spaceAbove) return { top: anchor.bottom + gap };
  return { bottom: window.innerHeight - anchor.top + gap };
}

/// `position: fixed` 用の style 文字列(left と、top または bottom)。
export function placementStyle(left: number, p: VerticalPlacement): string {
  return `left:${left}px;` + (p.top !== undefined ? `top:${p.top}px` : `bottom:${p.bottom}px`);
}

// ReactionPicker の実寸(px)。幅は ReactionPicker.svelte の w-[300px](狭い画面では max-w で 100vw-16px まで
// 縮む)、高さは検索欄と一覧(max-h-[320px])を合わせた最大値。空きが足りないときは MIN_H まで縮める。
const REACTION_PICKER_W = 300;
const REACTION_PICKER_H = 380;
const REACTION_PICKER_MIN_H = 160;

/// `:root` の CSS 変数(px)。未設定や px でない値は 0。
function rootPx(name: string): number {
  return parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name)) || 0;
}

/// リアクション(絵文字)ピッカーの `position: fixed` の座標と高さの上限。ステータスバー・ナビゲーションバー・
/// キーボードに重ならない範囲に収める。`align` は横の揃え先(アンカーの左端 / 右端)。下に入らなければ上に出す。
/// `maxHeight` は呼び出し側が `--picker-max-h` に設定する。
export function placeReactionPicker(
  anchor: { top: number; bottom: number; left: number; right: number },
  align: "start" | "end",
  gap = 4,
): { left: number; top: number; maxHeight: number } {
  const margin = 8;
  const width = Math.min(REACTION_PICKER_W, window.innerWidth - margin * 2);
  const preferredLeft = align === "start" ? anchor.left : anchor.right - width;
  const left = Math.max(margin, Math.min(preferredLeft, window.innerWidth - width - margin));
  const topLimit = rootPx("--safe-top") + margin;
  const bottomLimit = window.innerHeight - Math.max(keyboardInset(), rootPx("--safe-bottom")) - margin;
  const maxHeight = Math.min(REACTION_PICKER_H, Math.max(REACTION_PICKER_MIN_H, bottomLimit - topLimit));
  const fitsBelow = bottomLimit - anchor.bottom >= maxHeight;
  const preferredTop = fitsBelow ? anchor.bottom + gap : anchor.top - maxHeight - gap;
  const top = Math.max(topLimit, Math.min(preferredTop, bottomLimit - maxHeight));
  return { left, top, maxHeight };
}

/// キーボードやシステムバーの高さ(`<html>` の inline style の CSS 変数。lib/nativeInsets.ts が設定する)が
/// 変わるたびに呼ぶ。開いたままのポップオーバーを置き直すのに使う。戻り値で監視をやめる。
export function watchInsets(onChange: () => void): () => void {
  const observer = new MutationObserver(onChange);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["style"] });
  return () => observer.disconnect();
}

/// メニューの上端。`top` に置くと `bottom` を超える場合は、収まる位置まで上げる(上端は 8px)。
export function clampMenuTop(top: number, menuHeight: number, bottom: number): number {
  return Math.max(8, Math.min(top, bottom - menuHeight - 8));
}
