<script lang="ts">
  import { t } from "../lib/i18n";
  // ProfileModal の「…」メニュー(Issue #545 / #546)。見た目と項目は NoteMenu に揃える。
  // 非同期処理とエラー表示は呼び出し側(ProfileModal)が持つ。ここは表示と選択だけ
  // (リストの取得とトグルの状態だけは、サブメニューの UserListsPanel が持つ)。
  import {
    Ban,
    ChevronLeft,
    ChevronRight,
    Eye,
    EyeOff,
    ExternalLink,
    Flag,
    ListPlus,
    Puzzle,
    Repeat2,
  } from "@lucide/svelte";
  import type { MutePeriod, UserListMembership } from "../bindings/tauri.gen";
  import UserListsPanel from "./UserListsPanel.svelte";
  import { isRunning, type PluginMenuItem } from "../lib/plugins.svelte";

  let {
    muted = null,
    onmute = () => {},
    onunmute = () => {},
    renoteMuted = null,
    onrenotemute = () => {},
    onunrenotemute = () => {},
    blocking = null,
    onblock = () => {},
    onunblock = () => {},
    loadLists,
    togglelist,
    profileUrl = null,
    onopen = () => {},
    onreport,
    pluginItems = [],
    onplugin = () => {},
  }: {
    /// null は「サーバーが返さなかった」。ミュート項目は出さない(以下の各フラグも同じ)。
    muted?: boolean | null;
    onmute?: (period: MutePeriod) => void;
    onunmute?: () => void;
    /// null は「サーバーが返さなかった」。その項目は出さない。
    renoteMuted?: boolean | null;
    onrenotemute?: () => void;
    onunrenotemute?: () => void;
    blocking?: boolean | null;
    /// 「ブロック」を押したときに呼ぶ。確認ダイアログは呼び出し側が出す。
    onblock?: () => void;
    onunblock?: () => void;
    /// 両方あるときだけ「リストに追加」を出す。
    loadLists?: () => Promise<UserListMembership[]>;
    togglelist?: (listId: string, add: boolean) => Promise<void>;
    /// リモートユーザーの元ページ。null なら「ブラウザで開く」を出さない。
    profileUrl?: string | null;
    onopen?: () => void;
    /// あるときだけ「通報」を出す。ダイアログは呼び出し側が出す。
    onreport?: () => void;
    pluginItems?: PluginMenuItem[];
    onplugin?: (item: PluginMenuItem) => void;
  } = $props();

  // Misskey Web の「ミュートする期限」と同じ選択肢(既定の無期限が先頭)。
  const PERIODS: { value: MutePeriod; label: () => string }[] = [
    { value: "indefinitely", label: () => t("profile_mute_indefinitely") },
    { value: "tenMinutes", label: () => t("profile_mute_10min") },
    { value: "oneHour", label: () => t("profile_mute_1hour") },
    { value: "oneDay", label: () => t("profile_mute_1day") },
    { value: "oneWeek", label: () => t("profile_mute_1week") },
  ];

  // "root": 項目の一覧 / "period": 期間の選択 / "lists": リストへの追加。同じパネルの中で切り替える。
  let view = $state<"root" | "period" | "lists">("root");

  const ITEM =
    "box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-foreground hover:bg-muted";
  const DANGER_ITEM =
    "box-border flex w-full items-center gap-1.5 rounded-md px-2 py-1.5 text-left text-sm text-destructive hover:bg-muted";
</script>

<div
  class="w-[220px] rounded-lg border border-border bg-background p-1 shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
  data-testid="user-menu"
>
  {#if view === "root"}
    {#if muted === true}
      <button type="button" class={ITEM} onclick={onunmute}>
        <Eye size={16} />
        {t("profile_unmute")}
      </button>
    {:else if muted === false}
      <button type="button" class={ITEM} onclick={() => (view = "period")}>
        <EyeOff size={16} />
        {t("profile_mute")}
        <ChevronRight size={16} class="ml-auto" />
      </button>
    {/if}
    {#if renoteMuted === true}
      <button type="button" class={ITEM} onclick={onunrenotemute}>
        <Repeat2 size={16} />
        {t("profile_renote_unmute")}
      </button>
    {:else if renoteMuted === false}
      <button type="button" class={ITEM} onclick={onrenotemute}>
        <Repeat2 size={16} />
        {t("profile_renote_mute")}
      </button>
    {/if}
    {#if blocking === true}
      <button type="button" class={ITEM} onclick={onunblock}>
        <Ban size={16} />
        {t("profile_unblock")}
      </button>
    {:else if blocking === false}
      <button type="button" class={ITEM} onclick={onblock}>
        <Ban size={16} />
        {t("profile_block")}
      </button>
    {/if}
    {#if loadLists && togglelist}
      <button type="button" class={ITEM} onclick={() => (view = "lists")}>
        <ListPlus size={16} />
        {t("profile_list_add")}
        <ChevronRight size={16} class="ml-auto" />
      </button>
    {/if}
    {#if profileUrl}
      <button type="button" class={ITEM} onclick={onopen}>
        <ExternalLink size={16} />
        {t("common_open_in_browser")}
      </button>
    {/if}
    {#if onreport}
      <div class="my-1 h-px bg-border" role="separator"></div>
      <button type="button" class={DANGER_ITEM} onclick={onreport}>
        <Flag size={16} />
        {t("profile_report")}
      </button>
    {/if}
    {#if pluginItems.length > 0}
      <div class="my-1 h-px bg-border" role="separator"></div>
      <div class="max-h-[40vh] overflow-y-auto">
        {#each pluginItems as item (item.key)}
          <button
            type="button"
            class="{ITEM} disabled:cursor-default disabled:opacity-50"
            title={item.pluginName}
            disabled={isRunning(item.key)}
            onclick={() => onplugin(item)}
          >
            <Puzzle size={16} class="flex-none" />
            <span class="min-w-0 truncate">{item.label}</span>
          </button>
        {/each}
      </div>
    {/if}
  {:else if view === "period"}
    <button type="button" class={ITEM} onclick={() => (view = "root")}>
      <ChevronLeft size={16} />
      {t("common_back")}
    </button>
    <span class="block px-2 py-1 text-xs text-muted-foreground">{t("profile_mute_period")}</span>
    {#each PERIODS as period (period.value)}
      <button type="button" class={ITEM} onclick={() => onmute(period.value)}>{period.label()}</button>
    {/each}
  {:else if loadLists && togglelist}
    <UserListsPanel load={loadLists} toggle={togglelist} onback={() => (view = "root")} />
  {/if}
</div>
