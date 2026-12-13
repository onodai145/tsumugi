<script lang="ts">
  import { t } from "../../lib/i18n";
  import { tick } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Modal from "../Modal.svelte";
  import { loadLicenses } from "../../lib/licenses";
  import type { LicenseBundle, LicenseComponent, LicenseEcosystem } from "../../lib/licenseTypes";

  // 第三者ライセンスの通知の一覧と本文(Issue #747)。本文は大きいので、選んだ部品の分だけ描画する。
  let { onclose }: { onclose: () => void } = $props();

  const LABELS = $derived<Record<LicenseEcosystem, string>>({
    app: t("settings_licenses_app"),
    rust: t("settings_licenses_rust"),
    npm: t("settings_licenses_npm"),
    android: t("settings_licenses_android"),
    other: t("settings_licenses_category_misc"),
  });

  let bundle = $state.raw<LicenseBundle | null | undefined>(undefined);
  let err = $state<string | null>(null);
  let selected = $state.raw<LicenseComponent | null>(null);
  let linkError = $state<string | null>(null);

  function open(url: string) {
    linkError = null;
    openUrl(url).catch((e) => (linkError = t("common_open_link_failed", { message: String(e) })));
  }

  // 数百 KB の本文がある。分けて、画面の外の分は描画を省けるようにする(content-visibility)。
  const CHUNK_LINES = 200;
  function chunks(text: string): string[] {
    const lines = text.split("\n");
    const out: string[] = [];
    for (let i = 0; i < lines.length; i += CHUNK_LINES) out.push(lines.slice(i, i + CHUNK_LINES).join("\n"));
    return out;
  }

  // 部品は数百件ある。本文は先頭から見せ、一覧に戻ったら元の位置に戻す。
  let scroller: HTMLDivElement | undefined;
  let listTop = 0;
  async function show(c: LicenseComponent | null) {
    if (c && scroller) listTop = scroller.scrollTop;
    linkError = null;
    selected = c;
    await tick();
    if (scroller) scroller.scrollTop = c ? 0 : listTop;
  }

  $effect(() => {
    loadLicenses().then(
      (b) => (bundle = b),
      (e) => (err = String(e)),
    );
  });
</script>

<Modal title={t("settings_licenses_title")} {onclose} width="640px" maxHeight="80vh">
  <div class="min-h-0 flex-1 overflow-y-auto" data-testid="licenses-scroll" bind:this={scroller}>
    {#if err}
      <p class="m-0 text-sm text-destructive">{err}</p>
    {:else if bundle === undefined}
      <p class="m-0 text-sm text-muted-foreground">{t("common_loading")}</p>
    {:else if bundle === null}
      <p class="m-0 text-sm text-muted-foreground">{t("settings_licenses_none")}</p>
    {:else if selected}
      <button type="button" class="mb-2 border-0 bg-transparent p-0 text-sm text-primary hover:underline" onclick={() => show(null)}>{t("settings_licenses_back")}</button>
      <h3 class="m-0 break-all text-sm font-bold">{selected.name} {selected.version}</h3>
      <p class="mt-0 mb-2 text-sm text-muted-foreground">{selected.license}</p>
      {#if selected.authors?.length}<p class="mt-0 mb-2 break-all text-sm">{selected.authors.join(", ")}</p>{/if}
      <div class="mb-2 flex gap-3">
        {#if selected.url}
          <button type="button" class="border-0 bg-transparent p-0 text-sm text-primary hover:underline" onclick={() => open(selected!.url!)}>{t("settings_licenses_project")}</button>
        {/if}
        {#if selected.sourceUrl}
          <button type="button" class="border-0 bg-transparent p-0 text-sm text-primary hover:underline" onclick={() => open(selected!.sourceUrl!)}>{t("settings_licenses_source")}</button>
        {/if}
      </div>
      {#if linkError}<p class="mt-0 mb-2 text-sm text-destructive">{linkError}</p>{/if}
      {#each selected.texts as i (i)}
        <div class="mb-3 rounded-lg border border-border p-2">
          {#each chunks(bundle.texts[i]) as part, n (n)}
            <pre class="m-0 whitespace-pre-wrap break-words text-xs [contain-intrinsic-size:auto_3200px] [content-visibility:auto]">{part}</pre>
          {/each}
        </div>
      {/each}
    {:else}
      {#each Object.entries(LABELS) as [ecosystem, label] (ecosystem)}
        {@const items = bundle.components.filter((c) => c.ecosystem === ecosystem)}
        {#if items.length}
          <h3 class="mb-1 mt-2 text-sm font-bold">{label}</h3>
          <ul class="m-0 list-none p-0">
            {#each items as c (c)}
              <li>
                <button type="button" class="flex w-full justify-between gap-3 border-0 bg-transparent px-0 py-1 text-left text-sm text-foreground hover:underline" onclick={() => show(c)}>
                  <span class="min-w-0 break-all">{c.name} {c.version}</span>
                  <span class="flex-none text-muted-foreground">{c.license}</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      {/each}
    {/if}
  </div>
</Modal>
