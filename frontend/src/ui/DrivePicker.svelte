<script lang="ts">
  import { t } from "../lib/i18n";
  import { formatNumber } from "../lib/format";
  import { commands, unwrap } from "../lib/ipc";
  import { Check } from "@lucide/svelte";
  import type { DriveFile, SourceItem } from "../bindings/tauri.gen";
  import { Button } from "$lib/components/ui/button";
  import Modal from "./Modal.svelte";

  let {
    accountId,
    onSelect,
    onclose,
  }: { accountId: string; onSelect: (files: DriveFile[]) => void; onclose: () => void } = $props();

  // バックエンド側の1ページ件数(DRIVE_LIST_LIMIT)と一致させる。返却件数がこれ未満なら終端。
  const FILES_LIMIT = 30;

  // ルートからの経路(パンくず)。空配列 = ルート。末尾が現在のフォルダ。
  let path = $state<SourceItem[]>([]);
  const currentFolderId = $derived(path.length > 0 ? path[path.length - 1].id : null);

  let folders = $state<SourceItem[]>([]);
  let files = $state<DriveFile[]>([]);
  let selected = $state<Map<string, DriveFile>>(new Map());
  let revealed = $state<Record<string, boolean>>({});
  let loading = $state(false);
  let loadingMore = $state(false);
  let noMoreFiles = $state(false);
  let err = $state<string | null>(null);
  let requestSeq = 0;

  async function refresh() {
    const seq = ++requestSeq;
    err = null;
    loading = true;
    loadingMore = false; // 進行中の追加読み込みは下の seq で無効になるので、そのbusyも引き継がない
    noMoreFiles = false;
    try {
      const [f, fl] = await Promise.all([
        unwrap(commands.listDriveFolders(accountId, currentFolderId)),
        unwrap(commands.listDriveFiles(accountId, currentFolderId, null)),
      ]);
      if (seq !== requestSeq) return; // 新しいナビゲーションで上書きされた古い応答は破棄
      folders = f;
      files = fl;
      if (fl.length < FILES_LIMIT) noMoreFiles = true;
    } catch (e) {
      if (seq !== requestSeq) return;
      err = String(e);
    } finally {
      if (seq === requestSeq) loading = false;
    }
  }

  async function loadMore() {
    if (files.length === 0 || loadingMore || noMoreFiles) return;
    const seq = requestSeq; // refresh と同じ世代。フォルダ移動で進むので、古い続きのページを捨てられる
    loadingMore = true;
    err = null;
    try {
      const older = await unwrap(
        commands.listDriveFiles(accountId, currentFolderId, files[files.length - 1].id),
      );
      if (seq !== requestSeq) return;
      files = [...files, ...older];
      if (older.length < FILES_LIMIT) noMoreFiles = true;
    } catch (e) {
      if (seq !== requestSeq) return;
      err = String(e);
    } finally {
      if (seq === requestSeq) loadingMore = false;
    }
  }

  function enterFolder(folder: SourceItem) {
    path = [...path, folder];
    void refresh();
  }

  // index === -1 でルートへ。それ以外は path[0..=index] まで残す。
  function goToBreadcrumb(index: number) {
    path = index < 0 ? [] : path.slice(0, index + 1);
    void refresh();
  }

  function toggleSelect(f: DriveFile) {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- 作り直して代入するので、素の Map でよい
    const next = new Map(selected);
    if (next.has(f.id)) next.delete(f.id);
    else next.set(f.id, f);
    selected = next;
  }

  function onFileClick(f: DriveFile) {
    if (f.isSensitive && !revealed[f.id]) {
      revealed = { ...revealed, [f.id]: true };
      return;
    }
    toggleSelect(f);
  }

  function confirm() {
    onSelect([...selected.values()]);
    onclose();
  }

  void refresh();
</script>

<Modal title={t("common_drive_select")} {onclose} width="520px" maxHeight="78vh">
  <nav class="mb-2.5 flex flex-none flex-wrap items-center gap-1 text-sm">
    <button
      type="button"
      class={path.length === 0
        ? "px-1 py-0.5 font-[inherit] font-semibold text-foreground"
        : "px-1 py-0.5 font-[inherit] text-muted-foreground"}
      onclick={() => goToBreadcrumb(-1)}>{t("drive_root")}</button
    >
    {#each path as p, i (p.id)}
      <span class="text-muted-foreground">/</span>
      <button
        type="button"
        class={i === path.length - 1
          ? "px-1 py-0.5 font-[inherit] font-semibold text-foreground"
          : "px-1 py-0.5 font-[inherit] text-muted-foreground"}
        onclick={() => goToBreadcrumb(i)}
      >
        {p.name || t("drive_untitled")}
      </button>
    {/each}
  </nav>

  {#if loading}
    <p class="text-sm text-muted-foreground">{t("common_loading")}</p>
  {:else}
    {#if folders.length === 0 && files.length === 0}
      <p class="text-sm text-muted-foreground">{t("drive_empty")}</p>
    {/if}
    <div class="grid min-h-0 flex-1 auto-rows-[84px] grid-cols-[repeat(auto-fill,minmax(84px,1fr))] gap-2 overflow-y-auto">
      {#each folders as f (f.id)}
        <button
          type="button"
          class="relative flex h-full w-full items-center justify-center overflow-hidden rounded-lg border border-border bg-muted p-1.5 text-xs break-all text-foreground"
          onclick={() => enterFolder(f)}
        >
          📁 {f.name || t("drive_untitled")}
        </button>
      {/each}
      {#each files as f (f.id)}
        <button
          type="button"
          class={selected.has(f.id)
            ? "relative flex h-full w-full items-center justify-center overflow-hidden rounded-lg border border-border bg-muted p-0 text-xs text-foreground outline outline-2 outline-offset-[-2px] outline-primary"
            : "relative flex h-full w-full items-center justify-center overflow-hidden rounded-lg border border-border bg-muted p-0 text-xs text-foreground"}
          onclick={() => onFileClick(f)}
        >
          {#if f.isSensitive && !revealed[f.id]}
            <span class="p-1 text-muted-foreground">{t("common_sensitive_reveal")}</span>
          {:else if f.mimeType.startsWith("image/")}
            <img src={f.thumbnailUrl ?? f.url} alt={f.name} loading="lazy" class="h-full w-full object-cover" />
          {:else}
            <span class="text-muted-foreground">{f.mimeType.split("/")[0] || "file"}</span>
          {/if}
          {#if selected.has(f.id)}
            <span
              class="absolute top-1 right-1 flex size-[18px] items-center justify-center rounded-full bg-primary text-white"
              ><Check size={16} /></span
            >
          {/if}
        </button>
      {/each}
    </div>
    {#if !noMoreFiles && files.length > 0}
      <Button
        type="button"
        variant="outline"
        size="sm"
        class="mt-2 self-center"
        disabled={loadingMore}
        onclick={loadMore}
      >
        {loadingMore ? t("common_loading") : t("drive_load_more")}
      </Button>
    {/if}
  {/if}

  {#if err}<p class="mt-2 flex-none text-sm break-words text-destructive">{err}</p>{/if}

  <div class="mt-3 flex flex-none items-center justify-between">
    <span class="text-sm text-muted-foreground">{t("drive_selected", { count: selected.size, shown: formatNumber(selected.size) })}</span>
    <Button type="button" variant="default" size="sm" disabled={selected.size === 0} onclick={confirm}
      >{t("drive_attach")}</Button
    >
  </div>
</Modal>
