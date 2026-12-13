<script lang="ts">
  import { t } from "../../lib/i18n";
  import SaveBar from "./SaveBar.svelte";
  import { app } from "../../lib/store.svelte";

  // 1行1エントリのテキストで編集
  let words = $state(app.mute.ngWords.join("\n"));
  let users = $state(app.mute.ngUsers.join("\n"));
  let instances = $state(app.mute.ngInstances.join("\n"));
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);

  const lines = (s: string) =>
    s
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean);

  async function save() {
    err = null;
    saved = false;
    busy = true;
    try {
      await app.setMute({
        ngWords: lines(words),
        ngUsers: lines(users),
        ngInstances: lines(instances),
      });
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="mb-2 mt-0 text-base font-semibold">{t("settings_mute_title")}</h3>
<p class="mb-3.5 mt-0 text-sm text-muted-foreground">{t("settings_mute_help")}</p>

<label id="field-mute-words" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_mute_words")}</span>
  <textarea class="resize-y rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground" rows="3" placeholder={t("settings_mute_words_placeholder")} bind:value={words}></textarea>
</label>
<label id="field-mute-users" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_mute_users")}</span>
  <textarea class="resize-y rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground" rows="2" placeholder="@spammer@example.com" bind:value={users} data-testid="mute-ng-users-textarea"></textarea>
</label>
<label id="field-mute-instances" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_mute_instances")}</span>
  <textarea class="resize-y rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground" rows="2" placeholder="spam.example" bind:value={instances}></textarea>
</label>

<SaveBar {busy} testid="mute-save" {saved} {err} onsave={save} />
