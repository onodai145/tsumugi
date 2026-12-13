<script lang="ts">
  import { t } from "../../lib/i18n";
  import SaveBar from "./SaveBar.svelte";
  import { app } from "../../lib/store.svelte";
  import SoundChoicePicker from "./SoundChoicePicker.svelte";

  let desktop = $state(app.notify.desktop);
  let sound = $state(app.notify.sound);
  let soundChoice = $state(app.notify.soundChoice ?? "");
  let soundInvalid = $state(false);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);

  // ピッカーが非表示(通知音オフ)の間は、入力途中の未検証な下書きではなく保存済みの値を送る。
  const effectiveSoundChoice = $derived(sound ? soundChoice : (app.notify.soundChoice ?? ""));

  const hasNotifyEnabledTab = $derived(
    app.groups.some((g) => g.tabs.some((t) => t.notifyDesktop || t.notifySound)),
  );

  async function save() {
    err = null;
    saved = false;
    busy = true;
    try {
      await app.setNotify({ desktop, sound, soundChoice: effectiveSoundChoice });
      desktop = app.notify.desktop; // 権限拒否で false に戻る場合を反映
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="mb-3.5 mt-0 text-base font-semibold">{t("settings_section_notify")}</h3>

<label id="field-notify-desktop" class="mb-2 flex items-center gap-2 text-sm"><input type="checkbox" bind:checked={desktop} /> {t("settings_notify_desktop")}</label>
<label id="field-notify-sound" class="mb-2 flex items-center gap-2 text-sm"><input type="checkbox" bind:checked={sound} /> {t("settings_notify_sound")}</label>

{#if sound}
  <div class="my-1 mb-3 flex flex-col gap-1.5 text-sm">
    <span class="text-muted-foreground">{t("settings_notify_sound_kind")}</span>
    <SoundChoicePicker bind:value={soundChoice} onvalidity={(v) => (soundInvalid = v)} />
  </div>
{/if}

<p class="my-2 mb-4 text-xs text-muted-foreground">
  {t("settings_notify_fires_before")}<b>{t("settings_notify_fires_column")}</b>{t("settings_notify_fires_or")}<b>{t("settings_notify_fires_tab")}</b>{t("settings_notify_fires_after")}
  {#if !hasNotifyEnabledTab}<br /><span class="text-[var(--warning)]">{t("settings_notify_no_enabled_tab")}</span>{/if}
</p>

<SaveBar {busy} disabled={soundInvalid} {saved} {err} onsave={save} />
