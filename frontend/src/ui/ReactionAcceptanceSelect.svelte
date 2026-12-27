<script lang="ts">
  import { t } from "../lib/i18n";
  import type { ReactionAcceptanceInput } from "../bindings/tauri.gen";
  import { Button } from "$lib/components/ui/button";
  import { SmilePlus } from "@lucide/svelte";
  import { placeVertically, placementStyle, type VerticalPlacement } from "../lib/popoverPosition";
  import { closeOnBack } from "../lib/closeOnBack";

  let {
    value = $bindable(),
  }: { value: ReactionAcceptanceInput } = $props();

  // ラベルは Misskey 本家 (ja-JP.yml) の文言に揃える。
  const OPTIONS = $derived<{ v: ReactionAcceptanceInput; label: string }[]>([
    { v: "all", label: t("compose_reaction_acceptance_all") },
    { v: "likeOnly", label: t("compose_reaction_acceptance_like_only") },
    { v: "likeOnlyForRemote", label: t("compose_reaction_acceptance_like_only_remote") },
    { v: "nonSensitiveOnly", label: t("compose_reaction_acceptance_non_sensitive") },
    { v: "nonSensitiveOnlyForLocalLikeOnlyForRemote", label: t("compose_reaction_acceptance_non_sensitive_like_only_remote") },
  ]);

  const current = $derived(OPTIONS.find((o) => o.v === value) ?? OPTIONS[0]);

  let open = $state(false);
  let trigger = $state<HTMLElement | null>(null);
  let pos = $state<({ left: number } & VerticalPlacement) | null>(null);

  const MENU_H = 260;

  function toggle() {
    if (open) {
      open = false;
      return;
    }
    const r = trigger?.getBoundingClientRect();
    if (r) pos = { left: r.left, ...placeVertically(r, MENU_H) };
    open = true;
  }

  function choose(v: ReactionAcceptanceInput) {
    value = v;
    open = false;
  }

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }
</script>

<Button
  type="button"
  variant="outline"
  size="sm"
  class={value !== "all" ? "border-primary text-primary" : ""}
  onclick={toggle}
  title={t("compose_reaction_acceptance_title", { label: current.label })}
  bind:ref={trigger}
><span class="inline-flex flex-none"><SmilePlus size={16} /></span><span class="whitespace-nowrap">{current.label}</span><span class="flex-none text-[0.7rem] text-muted-foreground">▾</span></Button>

{#if open && pos}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (open = false)} onclick={() => (open = false)} role="presentation">
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="fixed min-w-[260px] rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
      style={placementStyle(pos.left, pos)}
      onclick={(e) => e.stopPropagation()}
      role="listbox"
      tabindex="-1"
    >
      {#each OPTIONS as o (o.v)}
        <button
          type="button"
          class={o.v === value
            ? "active block w-full overflow-hidden text-ellipsis whitespace-nowrap rounded-md px-2.5 py-[7px] text-left font-[inherit] text-sm text-foreground hover:bg-muted"
            : "block w-full overflow-hidden text-ellipsis whitespace-nowrap rounded-md px-2.5 py-[7px] text-left font-[inherit] text-sm text-foreground hover:bg-muted"}
          onclick={() => choose(o.v)}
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
