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
// 縮む)、高さは検索欄と一覧(max-h-[320px])を合わせた最大値。
const REACTION_PICKER_W = 300;
const REACTION_PICKER_H = 380;

/// リアクション(絵文字)ピッカーの `position: fixed` の座標。画面内に収める。
/// `align` は横の揃え先(アンカーの左端 / 右端)。下に入らなければ上に出す。
export function placeReactionPicker(
  anchor: { top: number; bottom: number; left: number; right: number },
  align: "start" | "end",
  gap = 4,
): { left: number; top: number } {
  const margin = 8;
  const width = Math.min(REACTION_PICKER_W, window.innerWidth - margin * 2);
  const preferredLeft = align === "start" ? anchor.left : anchor.right - width;
  const left = Math.max(margin, Math.min(preferredLeft, window.innerWidth - width - margin));
  const fitsBelow = window.innerHeight - anchor.bottom >= REACTION_PICKER_H + margin;
  const preferredTop = fitsBelow ? anchor.bottom + gap : anchor.top - REACTION_PICKER_H - gap;
  const top = Math.max(margin, Math.min(preferredTop, window.innerHeight - REACTION_PICKER_H - margin));
  return { left, top };
}
