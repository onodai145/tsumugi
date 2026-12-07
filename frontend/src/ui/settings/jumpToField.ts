// 検索結果の選択後に、項目の位置へスクロールして一瞬強調する(Issue #211)。
export const HIGHLIGHT_CLASS = "settings-field-highlight";

const POLL_MS = 50;
let current: { el: HTMLElement; timer: ReturnType<typeof setTimeout> } | null = null;

/** 強調を外してタイマーを止める。新しい移動の前と、設定を閉じるときに呼ぶ。 */
export function cancelHighlight(): void {
  if (!current) return;
  clearTimeout(current.timer);
  current.el.classList.remove(HIGHLIGHT_CLASS);
  current = null;
}

function prefersReducedMotion(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * anchorId の要素へスクロールして強調する。読み込み後に描画される項目(MCP など)があるため、
 * 要素が現れるまで timeoutMs だけ待つ。現れなければ何もせず false(セクションの切替だけで済ませる)。
 */
export async function jumpToField(
  anchorId: string,
  opts: { timeoutMs?: number; highlightMs?: number } = {},
): Promise<boolean> {
  const { timeoutMs = 1000, highlightMs = 1500 } = opts;
  let el = document.getElementById(anchorId);
  for (let waited = 0; !el && waited < timeoutMs; waited += POLL_MS) {
    await sleep(POLL_MS);
    el = document.getElementById(anchorId);
  }
  if (!el) return false;

  cancelHighlight();
  el.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "center" });
  el.classList.add(HIGHLIGHT_CLASS);
  const target = el;
  current = {
    el: target,
    timer: setTimeout(() => {
      target.classList.remove(HIGHLIGHT_CLASS);
      if (current?.el === target) current = null;
    }, highlightMs),
  };
  return true;
}
