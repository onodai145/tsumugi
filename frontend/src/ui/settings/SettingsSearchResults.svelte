<script lang="ts">
  import { t } from "../../lib/i18n";
  import { SECTION_LABELS } from "./sections";
  import type { SearchEntry } from "./searchIndex";

  let {
    results,
    activeIndex,
    onselect,
  }: {
    results: readonly SearchEntry[];
    activeIndex: number;
    onselect: (entry: SearchEntry) => void;
  } = $props();

  // ↑↓ で選んだ候補が候補欄の外に出ないよう、見える位置までスクロールする(候補が多いセクション用)。
  $effect(() => {
    document.getElementById(`settings-search-option-${activeIndex}`)?.scrollIntoView({ block: "nearest" });
  });
</script>

{#if results.length === 0}
  <p class="m-0 px-2.5 py-2 text-sm text-muted-foreground" role="status" data-testid="settings-search-empty">
    {t("settings_search_no_results")}
  </p>
{:else}
  <div id="settings-search-results" role="listbox" aria-label={t("settings_search_results_label")} class="flex flex-col gap-0.5">
    {#each results as r, i (r.section + "/" + r.fieldLabel())}
      <button
        type="button"
        role="option"
        tabindex="-1"
        id={`settings-search-option-${i}`}
        aria-selected={i === activeIndex}
        class="rounded-md px-2.5 py-2 text-left text-foreground hover:bg-background aria-selected:bg-background aria-selected:ring-2 aria-selected:ring-ring/50"
        data-testid="settings-search-result"
        onclick={() => onselect(r)}
      >
        <span class="block text-sm">{r.fieldLabel()}</span>
        <span class="block text-xs text-muted-foreground">{SECTION_LABELS[r.section]()}</span>
      </button>
    {/each}
  </div>
{/if}
