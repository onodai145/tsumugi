<script lang="ts">
  import { uiMessageText } from "../lib/uiMessage";
  import { t } from "../lib/i18n";
  import { untrack } from "svelte";
  import { Button } from "$lib/components/ui/button";
  import Modal from "./Modal.svelte";
  import { commands, unwrapAcc } from "../lib/ipc";
  import type { LocalScheduledNote, ScheduledNote } from "../bindings/tauri.gen";
  import { localScheduleNotice, localStatusLabel, type ScheduledListItem } from "../lib/scheduledList";
  import { formatDateTime } from "../lib/format";

  let {
    accountId,
    serverSide,
    reloadToken,
    onrestore,
    onclose,
  }: {
    accountId: string;
    /// サーバー予約(notes/drafts)も一覧に含めるか。含めないアカウントでも、ローカル予約は常に出す。
    serverSide: boolean;
    /// 値が変わったらローカル予約を読み直す(予約の投稿・失敗・期限切れのイベントで増える)。
    reloadToken: number;
    /// 「作成欄に戻す」。呼び出し側(ComposeBar)が内容の読み込みと予約の削除を行う。
    onrestore: (item: ScheduledListItem) => void;
    onclose: () => void;
  } = $props();

  // list_scheduled_notes の1回の取得件数。これだけ返ったら続きがあるとみなす。
  const PAGE_SIZE = 30;

  let serverItems = $state<ScheduledNote[]>([]);
  let localItems = $state<LocalScheduledNote[]>([]);
  let serverLoading = $state(false);
  let localLoading = $state(true);
  let hasMore = $state(false);
  let serverErr = $state<string | null>(null);
  let localErr = $state<string | null>(null);
  let actionErr = $state<string | null>(null);
  // カーソルは表示順(予約日時の昇順)ではなくサーバーが返した順の最後の ID。
  let cursor: string | null = null;
  // reloadAll で進む世代。進行中の loadServer が古い応答を、読み直した一覧へ追記しないようにする。
  let serverGen = 0;
  let seenToken = untrack(() => reloadToken);

  const rows = $derived<ScheduledListItem[]>(
    [
      ...serverItems.map((note): ScheduledListItem => ({ origin: "server", note })),
      ...localItems.map(
        (l): ScheduledListItem => ({
          origin: "local",
          note: l.note,
          status: l.status,
          error: l.errorMessage ? uiMessageText(l.errorMessage) : l.error,
        }),
      ),
    ].sort((a, b) => a.note.scheduledAt - b.note.scheduledAt),
  );
  const err = $derived(serverErr ?? localErr ?? actionErr);
  const loadFailed = $derived(serverErr !== null || localErr !== null);

  async function loadServer() {
    if (!serverSide) return;
    const gen = serverGen;
    serverLoading = true;
    serverErr = null;
    try {
      const page = await unwrapAcc(accountId, commands.listScheduledNotes(accountId, cursor, PAGE_SIZE));
      if (gen !== serverGen) return;
      serverItems = [...serverItems, ...(page ?? [])];
      hasMore = (page?.length ?? 0) >= PAGE_SIZE;
      if (page && page.length > 0) cursor = page[page.length - 1].id;
    } catch (e) {
      if (gen !== serverGen) return;
      serverErr = String(e);
    } finally {
      if (gen === serverGen) serverLoading = false;
    }
  }

  async function loadLocal() {
    localLoading = true;
    localErr = null;
    try {
      localItems = (await unwrapAcc(accountId, commands.listLocalScheduledNotes(accountId))) ?? [];
    } catch (e) {
      localErr = String(e);
    } finally {
      localLoading = false;
    }
  }

  function reloadAll() {
    serverGen++; // 進行中の loadServer を無効にする
    serverItems = [];
    cursor = null;
    void loadServer();
    void loadLocal();
  }

  void loadServer();
  void loadLocal();

  // 予約の投稿・失敗・期限切れ(イベント)で、ローカル予約だけを読み直す。
  $effect(() => {
    const t = reloadToken;
    if (t === seenToken) return;
    seenToken = t;
    void loadLocal();
  });

  async function cancel(item: ScheduledListItem) {
    actionErr = null;
    try {
      if (item.origin === "server") {
        await unwrapAcc(accountId, commands.cancelScheduledNote(accountId, item.note.id));
        serverItems = serverItems.filter((n) => n.id !== item.note.id);
      } else {
        await unwrapAcc(accountId, commands.cancelLocalScheduledNote(accountId, item.note.id));
        localItems = localItems.filter((l) => l.note.id !== item.note.id);
      }
    } catch (e) {
      actionErr = String(e);
    }
  }

  async function runNow(item: ScheduledListItem) {
    actionErr = null;
    try {
      await unwrapAcc(accountId, commands.postLocalScheduledNow(accountId, item.note.id));
    } catch (e) {
      actionErr = String(e);
    } finally {
      await loadLocal();
    }
  }

  /// サーバー予約で、予約時刻を過ぎても残っている=サーバーが投稿に失敗したもの。
  const isServerFailed = (n: ScheduledNote) => n.scheduledAt * 1000 <= Date.now();
  const formatAt = (n: ScheduledNote) => formatDateTime(new Date(n.scheduledAt * 1000));
  const VISIBILITY_LABEL = $derived<Record<string, string>>({
    public: t("common_visibility_public"),
    home: t("common_visibility_home"),
    followers: t("common_visibility_followers"),
    specified: t("common_visibility_specified"),
  });
</script>

<Modal title={t("scheduled_title")} {onclose} width="520px" maxHeight="80vh">
  {#if err}
    <p class="mb-2 mt-0 whitespace-pre-wrap break-words text-sm text-destructive">{err}</p>
  {/if}
  {#if (serverLoading || localLoading) && rows.length === 0}
    <div class="py-3 text-sm text-muted-foreground">{t("common_loading")}</div>
  {:else if loadFailed && rows.length === 0}
    <!-- 取得失敗を「予約なし」と誤解して二重に予約しないよう、空表示は出さず再読み込みだけ出す -->
    <div class="flex justify-center py-2">
      <Button type="button" variant="outline" size="sm" data-testid="scheduled-retry" onclick={reloadAll}>{t("scheduled_reload")}</Button>
    </div>
  {:else if rows.length === 0}
    <div class="py-3 text-sm text-muted-foreground" data-testid="scheduled-empty">{t("scheduled_empty")}</div>
  {:else}
    <div class="min-h-0 flex-1 overflow-y-auto">
      {#each rows as item (item.origin + ":" + item.note.id)}
        {@const n = item.note}
        {@const statusLabel = item.origin === "local" ? localStatusLabel(item.status) : null}
        <div class="border-b border-border py-2 last:border-b-0" data-testid={`scheduled-item-${n.id}`}>
          <div class="mb-1 flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground">
            <span>{formatAt(n)}</span>
            <span>{VISIBILITY_LABEL[n.visibility] ?? n.visibility}</span>
            {#if item.origin === "server" && isServerFailed(n)}
              <span class="font-semibold text-destructive" data-testid={`scheduled-failed-${n.id}`}>{t("scheduled_failed")}</span>
            {/if}
            {#if statusLabel}
              <span class="font-semibold text-destructive" data-testid={`scheduled-local-status-${n.id}`}>{statusLabel}</span>
            {/if}
          </div>
          <div class="mb-1.5 line-clamp-3 whitespace-pre-wrap break-words text-sm text-foreground">{n.text.trim() || t("common_no_text")}</div>
          {#if item.origin === "local" && item.status === "pending"}
            <div class="mb-1.5 text-xs text-muted-foreground" data-testid={`scheduled-local-notice-${n.id}`}>{localScheduleNotice()}</div>
          {/if}
          {#if item.origin === "local" && item.error}
            <div class="mb-1.5 whitespace-pre-wrap break-words text-xs text-destructive">{item.error}</div>
          {/if}
          {#if !(item.origin === "local" && item.status === "posting")}
            <div class="flex justify-end gap-1.5">
              {#if item.origin === "local" && (item.status === "expired" || item.status === "failed")}
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  data-testid={`scheduled-run-now-${n.id}`}
                  onclick={() => runNow(item)}
                >{t("scheduled_post_now")}</Button>
              {/if}
              <Button
                type="button"
                variant="outline"
                size="sm"
                data-testid={`scheduled-restore-${n.id}`}
                onclick={() => onrestore(item)}
              >{t("scheduled_restore")}</Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                data-testid={`scheduled-cancel-${n.id}`}
                onclick={() => cancel(item)}
              >{t("scheduled_cancel")}</Button>
            </div>
          {/if}
        </div>
      {/each}
      {#if hasMore}
        <div class="flex justify-center py-2">
          <Button type="button" variant="ghost" size="sm" disabled={serverLoading} data-testid="scheduled-more" onclick={loadServer}
            >{t("scheduled_load_more")}</Button
          >
        </div>
      {/if}
    </div>
  {/if}
</Modal>
