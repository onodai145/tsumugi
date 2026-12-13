<script lang="ts">
  import { t } from "../../lib/i18n";
  import type { SearchEntry } from "./searchIndex";

  let {
    query = $bindable(""),
    activeIndex = $bindable(0),
    results,
    onselect,
  }: {
    query: string;
    activeIndex: number;
    results: readonly SearchEntry[];
    onselect: (entry: SearchEntry) => void;
  } = $props();

  const searching = $derived(query.trim() !== "");

  function onkeydown(e: KeyboardEvent) {
    // 日本語入力の変換中は、確定の Enter や取り消しの Escape を検索側で扱わない。
    // ただし Escape は親(Modal)へ伝えない: 変換の取り消しで設定画面ごと閉じてしまうため。
    if (e.isComposing || e.keyCode === 229) {
      if (e.key === "Escape") e.stopPropagation();
      return;
    }
    if (e.key === "ArrowDown" && results.length > 0) {
      e.preventDefault();
      activeIndex = Math.min(results.length - 1, activeIndex + 1);
    } else if (e.key === "ArrowUp" && results.length > 0) {
      e.preventDefault();
      activeIndex = Math.max(0, activeIndex - 1);
    } else if (e.key === "Enter" && results.length > 0) {
      e.preventDefault();
      onselect(results[Math.min(activeIndex, results.length - 1)]);
    } else if (e.key === "Escape" && query !== "") {
      // 入力があるときの Escape は検索欄を空にするだけ。モーダルは閉じない。
      e.preventDefault();
      e.stopPropagation();
      query = "";
    }
  }
</script>

<input
  type="text"
  role="combobox"
  aria-label={t("settings_search_placeholder")}
  aria-expanded={searching && results.length > 0}
  aria-controls={searching && results.length > 0 ? "settings-search-results" : undefined}
  aria-activedescendant={searching && results.length > 0 ? `settings-search-option-${activeIndex}` : undefined}
  placeholder={t("settings_search_placeholder")}
  autocomplete="off"
  spellcheck="false"
  class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-sm text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
  data-testid="settings-search-input"
  bind:value={query}
  oninput={() => (activeIndex = 0)}
  {onkeydown}
/>
