// モバイルの戻る操作で閉じる画面の履歴管理(Issue #450、#825)。
//
// 開いている画面を開いた順の一覧(live)で持ち、履歴の段数を「起点 + 件数」に合わせる。
// history.state には段数を入れる。戻る操作(Android WebViewではgoBack→popstate)では、
// 着地した段数より上の画面を閉じる。件数の増減は数えず state の段数を読むので、
// WebViewが履歴を飛ばしても取りこぼさない。
//
// 段数だけを合わせるので、下の画面を先に閉じても上の画面は閉じない。同じタイミングの
// 「閉じる → 開く」は履歴を動かさず、前の段を引き継ぐ。
// 閉じたときの合わせ込みはマイクロタスクでまとめ、history.go() は同時に 1 つしか出さない
// (移動は非同期で、完了前の pushState は後から来る移動に消される)。

type Entry = { onclose: () => void; reflected: boolean };

// popstate が来ないまま履歴の移動待ちで固まらないための猶予(ms)
const GO_TIMEOUT_MS = 1000;

const live: Entry[] = [];
let inFlight = false;
let goTimer: ReturnType<typeof setTimeout> | undefined;
let syncScheduled = false;

function depthOf(state: unknown): number {
  return (state as { tsumugiModal?: number } | null)?.tsumugiModal ?? 0;
}

// 再読み込み前に積んだ段が残っていれば、その上から数える。
let base = typeof window !== "undefined" ? depthOf(history.state) : 0;

// reflected は「履歴の段数がその画面の位置まで届いた」印。届く前の画面は popstate で閉じない。
function markReflected() {
  for (const entry of live) entry.reflected = true;
}

function sync() {
  if (inFlight) return;
  const current = depthOf(history.state);
  if (current < base) base = current;
  const target = base + live.length;
  if (current > target) {
    inFlight = true;
    goTimer = setTimeout(onGoTimeout, GO_TIMEOUT_MS);
    // 1 段ずつ戻す。利用者の戻るが先に着地すると go の着地と取り違えるので、まとめて戻すと
    // 出し直した分が重なって、残すはずの画面まで閉じる。足りない分は着地のたびに出す。
    history.go(-1);
    return;
  }
  for (let d = current + 1; d <= target; d++) history.pushState({ tsumugiModal: d }, "");
  markReflected();
}

function onGoTimeout() {
  inFlight = false;
  // go はやり直さない(popstate が来ない環境で繰り返さない)。足りない分だけ積む。
  if (depthOf(history.state) > base + live.length) markReflected();
  else sync();
}

function scheduleSync() {
  if (syncScheduled) return;
  syncScheduled = true;
  queueMicrotask(() => {
    syncScheduled = false;
    sync();
  });
}

function onPopState(e: PopStateEvent) {
  const landed = depthOf(e.state);
  if (landed < base) base = landed;
  const wasInFlight = inFlight;
  inFlight = false;
  clearTimeout(goTimer);
  // 着地した段数より上の画面は履歴から外れている。onclose より先に一覧から抜く
  // (あとから呼ばれる release は何もしない。onclose が閉じるのを断っても戻さない)。
  const keep = landed - base;
  const closing = live.filter((entry, i) => i >= keep && entry.reflected);
  for (const entry of closing) live.splice(live.indexOf(entry), 1);
  for (const entry of closing.reverse()) entry.onclose();
  if (wasInFlight) sync();
}

if (typeof window !== "undefined") {
  window.addEventListener("popstate", onPopState);
}

/// 画面の表示開始時に呼ぶ。戻り値のreleaseは、画面が閉じられたとき(アンマウント時)に呼ぶ。
export function pushModalHistory(onclose: () => void): () => void {
  const entry: Entry = { onclose, reflected: false };
  live.push(entry);
  // 合わせ込みの待ちがあれば、そこでまとめて合わせる。
  if (!syncScheduled) sync();

  return () => {
    const i = live.indexOf(entry);
    if (i < 0) return;
    live.splice(i, 1);
    scheduleSync();
  };
}
