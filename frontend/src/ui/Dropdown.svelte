<script lang="ts" generics="T extends string">
  import { t } from "../lib/i18n";
  // 汎用の値+ラベル ドロップダウン（テーマ適用・portal で overflow 脱出）。
  import { Button } from "$lib/components/ui/button";
  import { placeVertically, placementStyle, type VerticalPlacement } from "../lib/popoverPosition";
  import { closeOnBack } from "../lib/closeOnBack";

  let {
    value = $bindable(),
    options,
    placeholder,
    testid,
  }: {
    value: T;
    options: { value: T; label: string }[];
    placeholder?: string;
    testid?: string;
  } = $props();

  const current = $derived(options.find((o) => o.value === value));

  let open = $state(false);
  let trigger = $state<HTMLElement | null>(null);
  let pos = $state<({ left: number; width: number } & VerticalPlacement) | null>(null);

  const MENU_H = 280;

  function toggle() {
    if (open) {
      open = false;
      return;
    }
    const r = trigger?.getBoundingClientRect();
    if (r) pos = { left: r.left, width: r.width, ...placeVertically(r, MENU_H) };
    open = true;
  }

  function choose(v: T) {
    value = v;
    open = false;
  }

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }
</script>

<Button type="button" variant="outline" size="sm" class="w-full justify-between" onclick={toggle} bind:ref={trigger} data-testid={testid}>
  <span class={current ? "overflow-hidden text-ellipsis whitespace-nowrap" : "overflow-hidden text-ellipsis whitespace-nowrap text-muted-foreground"}>{current?.label ?? placeholder ?? t("common_select")}</span>
  <!-- text-[0.7rem]はスタイルガイド(docs/design/style-guide.md §5)の対象外。小さめのシェブロンのため例外的に即値を維持。 -->
  <span class="flex-none text-[0.7rem] text-muted-foreground">▾</span>
</Button>

{#if open && pos}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (open = false)} onclick={() => (open = false)} role="presentation">
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fixed max-h-[280px] overflow-y-auto rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
      style={`${placementStyle(pos.left, pos)};min-width:${pos.width}px`}
      onclick={(e) => e.stopPropagation()}
      role="listbox"
      tabindex="-1"
    >
      {#each options as o (o.value)}
        <button
          type="button"
          class={o.value === value
            ? "active block w-full overflow-hidden text-ellipsis whitespace-nowrap rounded-md px-2.5 py-[7px] text-left font-[inherit] text-sm text-foreground hover:bg-muted"
            : "block w-full overflow-hidden text-ellipsis whitespace-nowrap rounded-md px-2.5 py-[7px] text-left font-[inherit] text-sm text-foreground hover:bg-muted"}
          data-testid={testid ? `${testid}-option-${o.value}` : undefined}
          onclick={() => choose(o.value)}
        >
          {o.label}
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .active {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
  }
</style>
