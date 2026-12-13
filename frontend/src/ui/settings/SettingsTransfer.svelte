<script lang="ts">
  import { t } from "../../lib/i18n";
  import { Button } from "$lib/components/ui/button";
  import SettingsImport from "./SettingsImport.svelte";
  import { commands, unwrap } from "../../lib/ipc";

  // インポート後にWebViewを読み込み直す。テストでは差し替える。
  let { reload = () => window.location.reload() }: { reload?: () => void } = $props();

  let busy = $state(false);
  let err = $state<string | null>(null);
  let message = $state<string | null>(null);
  let importBusy = $state(false);

  function defaultFileName(): string {
    const d = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    return `tsumugi-settings-${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}.json`;
  }

  async function exportSettings() {
    err = null;
    message = null;
    busy = true;
    try {
      // 保存ダイアログは Rust 側で開く(Issue #612)。キャンセルなら false。
      const saved = await unwrap(commands.exportSettings(defaultFileName()));
      if (saved) message = t("settings_transfer_exported");
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h4 class="mb-2 mt-4 text-sm font-semibold text-muted-foreground">{t("settings_transfer_title")}</h4>

<div class="mb-2 flex flex-wrap gap-2">
  <Button type="button" variant="outline" disabled={busy || importBusy} onclick={exportSettings}>{t("settings_transfer_export")}</Button>
  <SettingsImport
    {reload}
    disabled={busy}
    bind:busy={importBusy}
    onerror={(m) => {
      err = m;
      if (m === null) message = null;
    }}
  />
</div>
<p class="mb-2 mt-0 text-xs text-muted-foreground">
  {t("settings_transfer_help")}
</p>
{#if message}
  <p class="mb-2 mt-0 text-sm text-muted-foreground" data-testid="settings-transfer-message">{message}</p>
{/if}
{#if err}
  <p class="mb-2 mt-0 text-sm text-destructive" data-testid="settings-transfer-error">{err}</p>
{/if}
