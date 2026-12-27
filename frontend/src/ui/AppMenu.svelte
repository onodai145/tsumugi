<script lang="ts">
  import { t } from "../lib/i18n";
  // Issue #96: 「＋カラム」「設定」ボタンを投稿欄の隣（旧header）から、画面下部バーの
  // 左端のハンバーガーメニューへ移設。位置計算・portal・外側クリックで閉じる挙動は
  // Dropdown.svelte と同じパターン。画面最下部のバーなので常に上方向に開く。
  import { Menu, Plus, Search, Settings } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { closeOnBack } from "../lib/closeOnBack";

  let {
    onAddColumn,
    onOpenSearch,
    onOpenSettings,
  }: { onAddColumn: () => void; onOpenSearch: () => void; onOpenSettings: () => void } = $props();

  let open = $state(false);
  let trigger = $state<HTMLElement | null>(null);
  let pos = $state<{ left: number; bottom: number } | null>(null);

  function toggle() {
    if (open) {
      open = false;
      return;
    }
    const r = trigger?.getBoundingClientRect();
    if (r) pos = { left: r.left, bottom: window.innerHeight - r.top + 4 };
    open = true;
  }

  function pick(action: () => void) {
    open = false;
    action();
  }

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }
</script>

<!-- Backstage.svelte(ログバー)と隣接して並ぶため、そのバーの外枠(border-t/bg-card)と
     高さ(min-h-6 + pt-[3px] pb-[max(3px,var(--safe-bottom))])を正確に揃える
     （揃っていないと横並びflex行のalign-items:stretchでBackstage側に余白ができる）。
     self-endで行の下端に固定：Backstageはログ展開時に上へ可変長のログ一覧が伸び、
     下部バー自身は常に下端にあるため、AppMenu側も下端に揃えないと展開のたびにボタン位置がずれる。
     Backstage.svelte自体はログ専用の責務を保つため変更しない。 -->
<div
  class="flex min-h-6 flex-none items-center self-end border-t border-border bg-card pt-[3px] pr-1 pb-[max(3px,var(--safe-bottom))] pl-[max(8px,var(--safe-left))]"
>
  <Button type="button" variant="outline" size="icon-xs" onclick={toggle} bind:ref={trigger} title={t("common_menu")} data-testid="app-menu-trigger">
    <Menu size={16} />
  </Button>
</div>

{#if open && pos}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (open = false)} onclick={() => (open = false)} role="presentation">
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fixed w-[160px] rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
      style={`left:${pos.left}px;bottom:${pos.bottom}px`}
      onclick={(e) => e.stopPropagation()}
      role="menu"
      tabindex="-1"
    >
      <button
        type="button"
        role="menuitem"
        class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted"
        data-testid="app-menu-add-column"
        onclick={() => pick(onAddColumn)}
      >
        <Plus size={16} /> {t("column_add")}
      </button>
      <button
        type="button"
        role="menuitem"
        class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted"
        data-testid="app-menu-search"
        onclick={() => pick(onOpenSearch)}
      >
        <Search size={16} /> {t("common_search")}
      </button>
      <button
        type="button"
        role="menuitem"
        class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted"
        data-testid="app-menu-open-settings"
        onclick={() => pick(onOpenSettings)}
      >
        <Settings size={16} /> {t("common_settings")}
      </button>
    </div>
  </div>
{/if}
