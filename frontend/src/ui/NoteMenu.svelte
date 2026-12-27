<script lang="ts">
  import { t } from "../lib/i18n";
  import { onMount } from "svelte";
  import type { Note, Clip } from "../bindings/tauri.gen";
  import { app } from "../lib/store.svelte";
  import { isLocalTranslateEngine } from "../lib/translateLang";
  import { Star, Paperclip, ChevronRight, Trash2, Copy, Repeat2, ArrowDownToLine, Languages, Puzzle } from "@lucide/svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { actionsFor, isRunning, runPlugin, type PluginMenuItem } from "../lib/plugins.svelte";
  import { pushModalHistory } from "../lib/modalHistory";

  let {
    accountId,
    note,
    pureRenoteOf,
    tabId,
    listNoteId,
    ontranslate,
    onclose,
  }: {
    accountId: string;
    note: Note;
    pureRenoteOf?: Note;
    /// カラム内のトップレベルのノートのときだけ渡される(「この投稿より前を取得」の対象カラム)。
    tabId?: string;
    /// カラムの一覧に並んでいるノートのid(純リノートではリノート自身。`note` はリノート先になる)。
    listNoteId?: string;
    /// 渡されたときだけ「翻訳」項目を出す（Issue #440）。実際の翻訳と結果表示は呼び出し側（NoteCard）が持つ。
    ontranslate?: () => void;
    onclose: () => void;
  } = $props();

  const isOwnNote = $derived(app.accounts.find((a) => a.id === accountId)?.userId === note.user.id);
  const canUndoRenote = $derived(
    pureRenoteOf != null && app.accounts.find((a) => a.id === accountId)?.userId === pureRenoteOf.user.id,
  );
  let confirmDeleteOpen = $state(false);
  let confirmUndoRenoteOpen = $state(false);

  // モバイルでは戻る操作でメニューを閉じる(Issue #823)。このコンポーネントは開いている間だけ
  // 存在する。削除などの確認ダイアログは後から積むので、確認、メニューの順に閉じる。
  $effect(() => {
    if (!app.useMobileUi()) return;
    return pushModalHistory(() => onclose());
  });

  // 接続先サーバーで翻訳が使えるか(Issue #440)。取得できるまでは項目を出さない。
  let translatorAvailable = $state(false);
  onMount(() => {
    let cancelled = false;
    void app.getTranslatorAvailable(accountId).then((v) => {
      if (!cancelled) translatorAvailable = v;
    });
    return () => {
      cancelled = true;
    };
  });

  function translate() {
    ontranslate?.();
    onclose();
  }

  let clipSubmenuOpen = $state(false);
  let clips = $state<Clip[] | null>(null);
  let clipsLoading = $state(false);
  let clipsError = $state(false);
  let creatingClip = $state(false);
  let newClipName = $state("");
  let clipRowEl = $state<HTMLElement | null>(null);
  let submenuSide = $state<"right" | "left">("right");

  function copyText() {
    if (note.text) {
      navigator.clipboard.writeText(note.text).catch((e) => console.error(t("note_log_copy_failed"), e));
    }
    onclose();
  }

  function fetchOlder() {
    if (tabId && listNoteId) void app.fillGapBelow(tabId, listNoteId);
    onclose();
  }

  function toggleFavorite() {
    void app.toggleFavorite(accountId, note.id, note);
    onclose();
  }

  function requestDelete() {
    confirmDeleteOpen = true;
  }

  // 確認とメニューは、サーバーの応答を待たずに同時に閉じる。間に await を挟むと、戻る操作の
  // 履歴を戻す history.go() が 2 回に分かれ、1 回目の移動が終わる前に出た 2 回目が失われる
  // ことがある(Issue #823)。
  async function confirmDelete() {
    const [account, id] = [accountId, note.id];
    confirmDeleteOpen = false;
    onclose();
    await app.deleteNote(account, id);
  }

  function requestUndoRenote() {
    confirmUndoRenoteOpen = true;
  }

  async function confirmUndoRenote() {
    const [account, id] = [accountId, pureRenoteOf!.id];
    confirmUndoRenoteOpen = false;
    onclose();
    await app.deleteNote(account, id);
  }

  function openClipSubmenu() {
    clipSubmenuOpen = true;
    if (clipRowEl) {
      const r = clipRowEl.getBoundingClientRect();
      const SUBMENU_W = 200;
      submenuSide = r.right + SUBMENU_W <= window.innerWidth ? "right" : "left";
    }
    if (clips === null && !clipsLoading) {
      clipsLoading = true;
      clipsError = false;
      app
        .listClips(accountId)
        .then((list) => (clips = list))
        .catch(() => (clipsError = true))
        .finally(() => (clipsLoading = false));
    }
  }

  function pickClip(clip: Clip) {
    void app.addNoteToClip(accountId, clip.id, note.id);
    onclose();
  }

  function startCreateClip() {
    creatingClip = true;
    newClipName = "";
  }

  async function confirmCreateClip() {
    const name = newClipName.trim();
    if (!name) return;
    try {
      const clip = await app.createClip(accountId, name);
      await app.addNoteToClip(accountId, clip.id, note.id);
      onclose();
    } catch (e) {
      // creatingClip stays true so the create-row remains visible for retry
      console.error(t("note_log_clip_failed"), e);
    }
  }

  const pluginItems = $derived(actionsFor("note"));

  function pickPlugin(item: PluginMenuItem) {
    onclose();
    void runPlugin(accountId, item, { type: "note", noteId: note.id });
  }
</script>

<div class="w-[200px] rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]">
  {#if note.text}
    <button type="button" class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted" onclick={copyText}>
      <Copy size={16} />
      {t("note_copy_text")}
    </button>
  {/if}
  {#if note.text && ontranslate && translatorAvailable}
    <button type="button" class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted" onclick={translate}>
      <Languages size={16} />
      {isLocalTranslateEngine(app.ui.translateEngine) ? t("note_translate_plamo") : t("note_translate")}
    </button>
  {/if}
  {#if tabId && listNoteId}
    <button type="button" class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted" onclick={fetchOlder}>
      <ArrowDownToLine size={16} />
      {t("note_fetch_older")}
    </button>
  {/if}
  <button type="button" class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted" onclick={toggleFavorite}>
    <Star size={16} />
    {note.isFavoritedByMe ? t("note_unfavorite") : t("note_favorite")}
  </button>

  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="relative" role="presentation" bind:this={clipRowEl} onmouseenter={openClipSubmenu}>
    <button type="button" class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted" onclick={openClipSubmenu}>
      <Paperclip size={16} />
      {t("note_clip_add")}
      <ChevronRight size={16} class="ml-auto" />
    </button>

    {#if clipSubmenuOpen}
      <div
        class={submenuSide === "left"
          ? "absolute right-full top-0 max-h-[280px] w-[200px] overflow-y-auto rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
          : "absolute left-full top-0 max-h-[280px] w-[200px] overflow-y-auto rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]"}
      >
        {#if creatingClip}
          <div class="flex gap-1 p-1">
            <input
              class="box-border min-w-0 flex-1 rounded-md border border-border bg-muted px-1.5 py-1 text-sm text-foreground"
              placeholder={t("note_clip_name")}
              bind:value={newClipName}
              onkeydown={(e) => e.key === "Enter" && confirmCreateClip()}
            />
            <button type="button" class="rounded-md bg-primary px-2 py-1 text-sm text-primary-foreground disabled:cursor-default disabled:opacity-50" disabled={!newClipName.trim()} onclick={confirmCreateClip}>
              {t("common_create")}
            </button>
          </div>
        {:else}
          {#if clipsLoading}
            <span class="block px-2 py-1.5 text-sm text-muted-foreground">{t("common_loading")}</span>
          {:else if clipsError}
            <span class="block px-2 py-1.5 text-sm text-muted-foreground">{t("common_load_failed")}</span>
          {:else if clips && clips.length === 0}
            <span class="block px-2 py-1.5 text-sm text-muted-foreground">{t("note_clip_empty")}</span>
          {:else if clips}
            {#each clips as clip (clip.id)}
              <button type="button" class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted" onclick={() => pickClip(clip)}>{clip.name}</button>
            {/each}
          {/if}
          <button type="button" class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-primary hover:bg-muted" onclick={startCreateClip}>{t("note_clip_new")}</button>
        {/if}
      </div>
    {/if}
  </div>

  {#if isOwnNote}
    <button
      type="button"
      class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-muted"
      onclick={requestDelete}
    >
      <Trash2 size={16} />
      {t("common_delete")}
    </button>
  {/if}
  {#if canUndoRenote}
    <button
      type="button"
      class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-muted"
      onclick={requestUndoRenote}
    >
      <Repeat2 size={16} />
      {t("note_unrenote")}
    </button>
  {/if}
  {#if accountId && pluginItems.length > 0}
    <div class="my-1 h-px bg-border" role="separator"></div>
    <div class="max-h-[40vh] overflow-y-auto">
      {#each pluginItems as item (item.key)}
        <button
          type="button"
          class="box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted disabled:cursor-default disabled:opacity-50"
          title={item.pluginName}
          disabled={isRunning(item.key)}
          onclick={() => pickPlugin(item)}
        >
          <Puzzle size={16} class="flex-none" />
          <span class="min-w-0 truncate">{item.label}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>

{#if confirmDeleteOpen}
  <!-- NoteCard.svelte のノートメニュー自身のクリックアウト用backdropがz-[1010]で、
       ConfirmDialogの既定z-1000より上に乗ってクリックを奪ってしまうため、
       それより高いz-1020を明示的に渡す(ConfirmDialog.svelte参照)。 -->
  <ConfirmDialog
    title={t("note_delete_title")}
    message={t("note_delete_confirm")}
    confirmLabel={t("note_delete_action")}
    danger
    z={1020}
    onConfirm={confirmDelete}
    onCancel={() => (confirmDeleteOpen = false)}
  />
{/if}
{#if confirmUndoRenoteOpen}
  <ConfirmDialog
    title={t("note_unrenote_title")}
    message={t("note_unrenote_confirm")}
    confirmLabel={t("note_unrenote_action")}
    danger
    z={1020}
    onConfirm={confirmUndoRenote}
    onCancel={() => (confirmUndoRenoteOpen = false)}
  />
{/if}
