<script lang="ts">
  import { t } from "../../lib/i18n";
  import SaveBar from "./SaveBar.svelte";
  import SettingsTransfer from "./SettingsTransfer.svelte";
  import { app } from "../../lib/store.svelte";

  let noteCacheLimit = $state(app.ui.noteCacheLimit ?? 10000);
  let noteCacheMaxAgeDays = $state(app.ui.noteCacheMaxAgeDays ?? 0);
  let noteCacheMaxSizeMb = $state(app.ui.noteCacheMaxSizeMb ?? 0);
  let gapFillLimit = $state(app.ui.gapFillLimit ?? 200);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);

  async function save() {
    err = null;
    saved = false;
    busy = true;
    try {
      const cacheLimit = Math.min(100000, Math.max(0, Math.round(noteCacheLimit) || 0));
      noteCacheLimit = cacheLimit;
      const cacheMaxAge = Math.min(3650, Math.max(0, Math.round(noteCacheMaxAgeDays) || 0));
      noteCacheMaxAgeDays = cacheMaxAge;
      const cacheMaxSize = Math.min(10000, Math.max(0, Math.round(noteCacheMaxSizeMb) || 0));
      noteCacheMaxSizeMb = cacheMaxSize;
      const gapLimit = Math.min(1000, Math.max(0, Math.round(gapFillLimit) || 0));
      gapFillLimit = gapLimit;
      // 編集した項目だけを渡す。保存は直列化され、最新の app.ui にマージされる(Issue #614)。
      await app.updateUiPrefs({
        noteCacheLimit: cacheLimit,
        noteCacheMaxAgeDays: cacheMaxAge,
        noteCacheMaxSizeMb: cacheMaxSize,
        gapFillLimit: gapLimit,
      });
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="mb-3.5 mt-0 text-base font-semibold">{t("settings_section_data")}</h3>

<h4 class="mb-2 mt-0 text-sm font-semibold text-muted-foreground">{t("settings_data_note_cache")}</h4>

<label id="field-data-cache-max-notes" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_data_max_notes")}</span>
  <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="number" min="0" max="100000" step="500" bind:value={noteCacheLimit} />
</label>
<label id="field-data-cache-max-days" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_data_max_days")}</span>
  <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="number" min="0" max="3650" step="1" bind:value={noteCacheMaxAgeDays} />
</label>
<label id="field-data-cache-max-size" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_data_max_size")}</span>
  <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="number" min="0" max="10000" step="50" bind:value={noteCacheMaxSizeMb} />
</label>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  {t("settings_data_limits_help")}
</p>

<label id="field-data-startup-gap-fill" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_data_gap_fill")}</span>
  <input class="w-[140px] rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground" type="number" min="0" max="1000" step="50" bind:value={gapFillLimit} />
</label>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  {t("settings_data_gap_fill_help")}
</p>

<SettingsTransfer />

<SaveBar {busy} {saved} {err} onsave={save} />
