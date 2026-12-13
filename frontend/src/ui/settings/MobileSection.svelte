<script lang="ts">
  import { t } from "../../lib/i18n";
  import SaveBar from "./SaveBar.svelte";
  import { app } from "../../lib/store.svelte";

  let hapticsEnabled = $state(app.ui.hapticsEnabled ?? true);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);

  async function save() {
    err = null;
    saved = false;
    busy = true;
    try {
      // 編集した項目だけを渡す。保存は直列化され、最新の app.ui にマージされる(Issue #614)。
      await app.updateUiPrefs({
        hapticsEnabled,
      });
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="mb-3.5 mt-0 text-base font-semibold">{t("settings_section_mobile")}</h3>

<label id="field-mobile-haptics" class="mb-2 flex items-center gap-2 text-sm"
  ><input type="checkbox" bind:checked={hapticsEnabled} /> {t("settings_mobile_haptics")}</label
>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  {t("settings_mobile_haptics_help")}
</p>

<SaveBar {busy} {saved} {err} onsave={save} />
