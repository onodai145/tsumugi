<script lang="ts">
  import { t } from "../lib/i18n";
  import type { Snippet } from "svelte";
  import { ArrowLeft, X } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { app } from "../lib/store.svelte";
  import { pushModalHistory } from "../lib/modalHistory";
  import { keyboardInset } from "../lib/popoverPosition";
  import { escapeOnLostFocus } from "../lib/escapeOnLostFocus";

  let {
    title,
    onclose,
    children,
    width = "480px",
    maxHeight,
    compact = false,
  }: {
    title: string;
    onclose: () => void;
    children: Snippet;
    width?: string;
    maxHeight?: string;
    // true ならモバイルでも従来の箱型ダイアログのまま表示する(エラー表示など短い通知用)。
    compact?: boolean;
  } = $props();

  const mobile = $derived(app.useMobileUi());
  // モバイルUIでは全画面ページとして表示する(Issue #450)。
  const fullscreen = $derived(!compact && mobile);

  const bodyClass = $derived(
    fullscreen
      ? maxHeight
        ? "flex min-h-0 flex-1 flex-col overflow-y-auto scroll-pb-[var(--keyboard-inset)] p-4 pb-[max(1rem,var(--safe-bottom),calc(var(--keyboard-inset)_+_0.5rem))]"
        : "min-h-0 flex-1 overflow-y-auto scroll-pb-[var(--keyboard-inset)] p-4 pb-[max(1rem,var(--safe-bottom),calc(var(--keyboard-inset)_+_0.5rem))]"
      : maxHeight
        ? "flex flex-1 flex-col min-h-0"
        : "contents",
  );

  // 深くネストされたコンポーネントから呼ばれても
  // content-visibility/containの包含ブロックを脱出できるよう portal で body 直下に置く。
  // appendChild による移動は、フォーカス中の要素が子孫にあるとフォーカスを外してしまう。
  // 子がマウント時に当てたフォーカス(ComposeBarの返信・共有の事前入力)を保つため、移動後に戻す。
  function portal(node: HTMLElement) {
    const active = document.activeElement;
    document.body.appendChild(node);
    if (active instanceof HTMLElement && node.contains(active)) active.focus();
    return { destroy: () => node.remove() };
  }

  let modalEl: HTMLDivElement | undefined;

  // 子が既にモーダル内の要素へフォーカスしていれば奪わない(ComposeBarの返信・共有の事前入力は
  // マウント時に入力欄へフォーカスする。子のeffectの方が先に走るため、無条件にfocus()すると
  // モバイルのソフトキーボードが開かなくなる)。
  $effect(() => {
    if (modalEl && !modalEl.contains(document.activeElement)) modalEl.focus();
  });

  // adjustNothing のため WebView はキーボードで縮まず、ブラウザはフォーカス欄をスクロールして
  // 見せてくれない。--keyboard-inset が増えたとき(キーボードが出たとき)、フォーカス中の欄が
  // この画面の中にあれば、キーボードの上(scroll-padding-bottom ぶん手前)へスクロールする。
  $effect(() => {
    if (!fullscreen) return;
    const observer = new MutationObserver(() => {
      const active = document.activeElement;
      if (keyboardInset() > 0 && active instanceof HTMLElement && modalEl?.contains(active)) {
        active.scrollIntoView({ block: "nearest" });
      }
    });
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["style"] });
    return () => observer.disconnect();
  });

  // モバイルUIでは、箱型(compact)も含めて履歴を1つ積み、戻るジェスチャ/ボタンで閉じられるようにする(Issue #830)。
  // アンマウント時・モバイルUIでなくなった時にreleaseが呼ばれて履歴を戻す。
  // app.useMobileUi()をここで直接呼ばない: app.uiが差し替わるたびに積み直され、閉じる順番が入れ替わる。
  $effect(() => {
    if (!mobile) return;
    return pushModalHistory(() => onclose());
  });
</script>

<div
  class={fullscreen
    ? "fixed inset-0 z-[1000] bg-background"
    : "fixed inset-0 z-[1000] grid items-start justify-items-center overflow-y-auto bg-black/45 pt-[max(8vh,var(--safe-top))] pb-[max(8vh,var(--safe-bottom))]"}
  use:portal
  onclick={fullscreen ? undefined : onclose}
  onkeydown={(e) => e.key === "Escape" && onclose()}
  role="presentation"
>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class={fullscreen
      ? "flex h-full flex-col outline-none"
      : `w-[min(var(--modal-w),92vw)] rounded-xl border border-border bg-background p-4 ${maxHeight ? "flex flex-col" : ""}`}
    style={fullscreen ? undefined : `--modal-w:${width};${maxHeight ? ` max-height:${maxHeight};` : ""}`}
    bind:this={modalEl}
    use:escapeOnLostFocus={() => onclose()}
    onclick={(e) => e.stopPropagation()}
    role="dialog"
    aria-modal="true"
    tabindex="-1"
  >
    {#if fullscreen}
      <header
        class="flex h-[calc(3rem+var(--safe-top))] flex-none items-center gap-1 border-b border-border px-2 pt-[var(--safe-top)] font-semibold"
      >
        <Button variant="ghost" size="icon" onclick={onclose} data-testid="modal-close" aria-label={t("common_back")}
          ><ArrowLeft size={20} /></Button
        >
        <span class="min-w-0 truncate">{title}</span>
      </header>
    {:else}
      <header class="mb-3 flex flex-none items-center justify-between font-semibold">
        <span>{title}</span>
        <Button variant="ghost" size="icon-xs" onclick={onclose} data-testid="modal-close"><X size={16} /></Button>
      </header>
    {/if}
    <!-- 本文ラッパーはPC/モバイルで同じ要素のままクラスだけ切り替える。{#if}で分岐すると
         UIモード切替(設定の保存直後など)でchildrenが作り直され、内部の状態や表示が消える。 -->
    <div class={bodyClass}>
      {@render children()}
    </div>
  </div>
</div>
