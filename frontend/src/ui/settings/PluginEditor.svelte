<script lang="ts">
  import { t } from "../../lib/i18n";
  import { commands, unwrap } from "../../lib/ipc";
  import { app } from "../../lib/store.svelte";
  import { applyPluginList } from "../../lib/plugins.svelte";
  import { pushModalHistory } from "../../lib/modalHistory";
  import { Button } from "$lib/components/ui/button";
  import Modal from "../Modal.svelte";
  import ConfirmDialog from "../ConfirmDialog.svelte";
  import JsEditor from "./JsEditor.svelte";

  let {
    originalId,
    initial,
    onclose,
  }: { originalId: string | null; initial: string; onclose: () => void } = $props();

  // 開いた時点の内容だけを使う(エディターは開くたびに作り直される)。
  // svelte-ignore state_referenced_locally
  let source = $state(initial);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let confirmDiscard = $state(false);
  let historyGuard = $state(0);

  function requestClose() {
    if (busy) return;
    if (source !== initial) confirmDiscard = true;
    else onclose();
  }

  // 戻る操作で消費された履歴は Modal が積み直さないので、残ると決めたら自分で積む。
  // 積まないと、次の戻るが下の設定画面を閉じて、書きかけが消える。
  $effect(() => {
    if (historyGuard === 0 || !app.useMobileUi()) return;
    return pushModalHistory(requestClose);
  });

  function keepEditing() {
    confirmDiscard = false;
    historyGuard += 1;
  }

  async function save() {
    busy = true;
    err = null;
    try {
      const list = await unwrap(commands.savePlugin(originalId, source));
      // null は、承認されなかった場合。書いた内容は残す。
      if (list) {
        applyPluginList(list);
        onclose();
      }
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  title={originalId ? t("settings_plugins_editor_edit") : t("settings_plugins_editor_new")}
  onclose={requestClose}
  width="720px"
>
  <JsEditor bind:value={source} ariaLabel={t("settings_plugins_editor_label")} />
  {#if err}
    <p class="mb-0 mt-2 whitespace-pre-wrap break-words text-sm text-destructive" role="alert">{err}</p>
  {/if}
  <div class="mt-3 flex justify-end gap-2">
    <Button variant="outline" onclick={requestClose}>{t("common_cancel")}</Button>
    <Button onclick={save} disabled={busy} data-testid="plugin-save">{t("common_save")}</Button>
  </div>
</Modal>

{#if confirmDiscard}
  <ConfirmDialog
    message={t("settings_plugins_discard_confirm")}
    confirmLabel={t("settings_plugins_discard")}
    danger
    z={1020}
    onConfirm={onclose}
    onCancel={keepEditing}
  />
{/if}
