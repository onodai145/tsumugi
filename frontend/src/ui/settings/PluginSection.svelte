<script lang="ts">
  import { t } from "../../lib/i18n";
  import { onMount } from "svelte";
  import { commands, unwrap, type PluginInfo, type PluginList, type PluginPermission } from "../../lib/ipc";
  import { applyPluginList, loadPlugins, plugins } from "../../lib/plugins.svelte";
  import { uiMessageText } from "../../lib/uiMessage";
  import { Button } from "$lib/components/ui/button";
  import ConfirmDialog from "../ConfirmDialog.svelte";
  import PluginEditor from "./PluginEditor.svelte";
  import template from "../../lib/pluginTemplate.txt?raw";

  let busy = $state(false);
  let err = $state<string | null>(null);
  let removing = $state<PluginInfo | null>(null);
  let editing = $state<{ originalId: string | null; initial: string } | null>(null);

  async function edit(p: PluginInfo) {
    err = null;
    try {
      editing = { originalId: p.id, initial: await unwrap(commands.getPluginSource(p.id)) };
    } catch (e) {
      err = String(e);
    }
  }

  onMount(() => void loadPlugins());

  /// `f` の戻り値が一覧なら反映する。`null` は、利用者がやめた場合。
  async function run(f: () => Promise<PluginList | null>): Promise<boolean> {
    err = null;
    busy = true;
    try {
      const l = await f();
      if (l) applyPluginList(l);
      return true;
    } catch (e) {
      err = String(e);
      return false;
    } finally {
      busy = false;
    }
  }

  async function toggleAll(e: Event) {
    // await の後は e.currentTarget が null になるので、先に要素を持っておく。
    const el = e.currentTarget as HTMLInputElement;
    if (!(await run(() => unwrap(commands.setPluginsEnabled(el.checked))))) el.checked = plugins.enabled;
  }

  async function toggleOne(p: PluginInfo, e: Event) {
    const el = e.currentTarget as HTMLInputElement;
    if (!(await run(() => unwrap(commands.setPluginEnabled(p.id, el.checked))))) el.checked = p.enabled;
  }

  function addFile() {
    return run(() => unwrap(commands.addPluginFromFile()));
  }

  async function confirmRemove() {
    const p = removing;
    removing = null;
    if (p) await run(() => unwrap(commands.removePlugin(p.id)));
  }

  function permissionText(p: PluginPermission): string {
    return p === "clipboard:write" ? t("settings_plugins_perm_clipboard") : t("settings_plugins_perm_url");
  }

  function meta(p: PluginInfo): string {
    return [
      p.version && t("settings_plugins_version", { version: p.version }),
      p.author && t("settings_plugins_author", { author: p.author }),
    ]
      .filter(Boolean)
      .join(" / ");
  }
</script>

<section>
  <h3 class="mb-2 mt-0 text-base font-semibold">{t("settings_section_plugins")}</h3>
  <p class="mb-3.5 mt-0 text-sm text-muted-foreground">{t("settings_plugins_help")}</p>
  <p class="mb-3.5 mt-0 rounded-lg border border-border bg-muted px-2.5 py-2 text-sm" data-testid="plugins-warning">
    {t("settings_plugins_warning")}
  </p>

  <label id="field-plugins-enabled" class="mb-2 flex items-center gap-2 text-sm">
    <input type="checkbox" data-testid="plugins-enabled" checked={plugins.enabled} disabled={busy} onchange={toggleAll} />
    {t("settings_plugins_enable")}
  </label>

  {#if err}
    <p class="mb-2 mt-0 whitespace-pre-wrap break-words text-sm text-destructive" role="alert">{err}</p>
  {/if}

  <div id="field-plugins-add" class="mb-3.5 flex flex-wrap gap-2">
    <Button size="sm" variant="outline" disabled={busy} onclick={addFile} data-testid="plugins-add-file">
      {t("settings_plugins_add_file")}
    </Button>
    <Button
      size="sm"
      variant="outline"
      disabled={busy}
      onclick={() => (editing = { originalId: null, initial: template })}
      data-testid="plugins-add-code">{t("settings_plugins_add_code")}</Button
    >
  </div>

  <div id="field-plugins-list">
    {#if plugins.list.length === 0}
      <p class="m-0 text-sm text-muted-foreground">{t("settings_plugins_empty")}</p>
    {:else}
      <ul class="m-0 flex list-none flex-col gap-2 p-0">
        {#each plugins.list as p (p.id)}
          <li class="rounded-lg border border-border px-2.5 py-2 text-sm" data-testid={`plugin-${p.id}`}>
            <div class="flex items-center gap-2">
              <input
                type="checkbox"
                aria-label={t("settings_plugins_enable_item", { name: p.name })}
                data-testid={`plugin-enabled-${p.id}`}
                checked={p.enabled}
                disabled={busy}
                onchange={(e) => toggleOne(p, e)}
              />
              <span class="min-w-0 flex-1 break-words font-semibold">{p.name}</span>
              <Button
                size="sm"
                variant="ghost"
                class="flex-none"
                disabled={busy}
                onclick={() => edit(p)}
                data-testid={`plugin-edit-${p.id}`}>{t("common_edit")}</Button
              >
              <Button
                size="sm"
                variant="ghost"
                class="flex-none text-destructive"
                disabled={busy}
                onclick={() => (removing = p)}
                data-testid={`plugin-remove-${p.id}`}>{t("common_delete")}</Button
              >
            </div>
            {#if meta(p)}<p class="m-0 text-xs text-muted-foreground">{meta(p)}</p>{/if}
            {#if p.description}<p class="m-0 break-words">{p.description}</p>{/if}
            {#if p.problem}<p class="m-0 break-words text-destructive">{uiMessageText(p.problem)}</p>{/if}
            {#if p.permissions.length > 0}
              <p class="m-0 break-words text-xs text-muted-foreground">
                {t("settings_plugins_permissions", { list: p.permissions.map(permissionText).join(", ") })}
              </p>
            {/if}
            {#if p.apiWrite.length > 0}
              <p class="m-0 break-words text-xs text-muted-foreground">
                {t("settings_plugins_api_write", { list: p.apiWrite.join(", ") })}
              </p>
            {/if}
            {#if p.apiRead.length > 0}
              <p class="m-0 break-words text-xs text-muted-foreground">
                {t("settings_plugins_api_read", { list: p.apiRead.join(", ") })}
              </p>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

{#if removing}
  <ConfirmDialog
    title={t("settings_plugins_remove_title")}
    message={t("settings_plugins_remove_confirm", { name: removing.name })}
    confirmLabel={t("settings_plugins_remove_action")}
    danger
    z={1020}
    onConfirm={confirmRemove}
    onCancel={() => (removing = null)}
  />
{/if}

{#if editing}
  <PluginEditor originalId={editing.originalId} initial={editing.initial} onclose={() => (editing = null)} />
{/if}
