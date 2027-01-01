<script lang="ts">
  import { t } from "../lib/i18n";
  import { untrack } from "svelte";
  import { app } from "../lib/store.svelte";
  import type { TabView } from "../lib/store.svelte";
  import AccountSelect from "./AccountSelect.svelte";
  import Dropdown from "./Dropdown.svelte";
  import SoundChoicePicker from "./settings/SoundChoicePicker.svelte";
  import TqlCompletionField from "../input/TqlCompletionField.svelte";
  import type { ColumnKind, FilterQuery, UserList, SourceItem } from "../bindings/tauri.gen";
  import { commands, type Voice } from "../lib/ipc";
  import { isVoiceOfEngine, type ColumnSpeechValue } from "../lib/speechDefaults";
  import Modal from "./Modal.svelte";
  import { Button } from "$lib/components/ui/button";

  // editTab を渡すと「編集」モード（アカウントは固定、ソース/フィルタ/名前を変更）。
  let {
    onclose,
    groupId,
    editTab,
  }: { onclose: () => void; groupId: string | null; editTab?: TabView } = $props();
  // モーダルは開くたび再生成されるので editTab は初期値スナップショットで扱う。
  const edit = untrack(() => editTab);
  const isEdit = !!edit;

  type SrcType =
    | "home"
    | "local"
    | "hybrid"
    | "global"
    | "list"
    | "antenna"
    | "channel"
    | "user"
    | "tag"
    | "search"
    | "notifications";
  const srcOptions = $derived<{ v: SrcType; label: string }[]>([
    { v: "home", label: t("column_add_source_home") },
    { v: "local", label: t("column_add_source_local") },
    { v: "hybrid", label: t("column_add_source_hybrid") },
    { v: "global", label: t("column_add_source_global") },
    { v: "list", label: t("column_add_source_list") },
    { v: "antenna", label: t("column_add_source_antenna") },
    { v: "channel", label: t("column_add_source_channel") },
    { v: "user", label: t("column_add_source_user") },
    { v: "tag", label: t("column_add_source_tag") },
    { v: "search", label: t("column_add_source_search") },
    { v: "notifications", label: t("column_add_source_notifications") },
  ]);

  const k = edit?.kind;
  // エキスパートモード: from/where全文を自分で書く(複数ソース対応)。ソース選択等のガイド付き
  // フィールドは全て隠し、1つのテキストエリアのみ表示する。
  let uiMode = $state<"guided" | "expert">(k?.type === "tql" ? "expert" : "guided");
  let tqlText = $state(k?.type === "tql" && edit?.filter.kind === "tql" ? edit.filter.value : "");
  let tqlErr = $state<string | null>(null);
  async function onTqlInput() {
    submitErr = null;
    if (!tqlText.trim()) {
      tqlErr = null;
      return;
    }
    tqlErr = await app.validateTqlQuery(tqlText);
  }

  let accountId = $state(edit?.accountId ?? app.defaultAccountId());
  let sourceType = $state<SrcType>((k?.type as SrcType) ?? "home");
  let searchQuery = $state(k?.type === "search" ? k.query : "");
  let listId = $state(k?.type === "list" ? k.listId : "");
  let lists = $state<UserList[]>([]);
  let antennaId = $state(k?.type === "antenna" ? k.antennaId : "");
  let antennas = $state<SourceItem[]>([]);
  let channelId = $state(k?.type === "channel" ? k.channelId : "");
  let channels = $state<SourceItem[]>([]);
  let userAcct = $state("");
  // User 編集時は元の userId を保持（acct 未入力なら維持）
  const editUserId = k?.type === "user" ? k.userId : "";
  let tagText = $state(k?.type === "tag" ? k.tag : "");
  let name = $state(edit?.customTitle ?? "");
  // 新規作成時の既定は通知タブのみON（Global等の高頻度タブでの通知過多を避ける）。
  // ソース種別を後で切り替えても追従させない（ユーザの選択を上書きしないため）ので untrack で初期値を固定する。
  let notifyDesktop = $state(edit?.notifyDesktop ?? untrack(() => sourceType === "notifications"));
  let notifySound = $state(edit?.notifySound ?? untrack(() => sourceType === "notifications"));
  // 空文字＝設定→通知のグローバル選択を継承
  let notifySoundChoice = $state(edit?.notifySoundChoice ?? "");
  let soundInvalid = $state(false);
  // 読み上げ(Issue #625)。通知カラムは対象外(ノートのタイムラインだけを読む)。
  let speechEnabled = $state(edit?.speech.enabled ?? false);
  let speakAuthor = $state(edit?.speech.speakAuthor ?? true);
  let queueLimit = $state(edit?.speech.queueLimit ?? 5);
  let speechVoiceId = $state(edit?.speech.voiceId ?? "");
  let speechVoices = $state<Voice[]>([]);
  /// 表示する声。別のエンジンの ID が残っているときは、読み上げと同じく「既定の声」にする(保存値は変えない)。
  const shownVoiceId = $derived(isVoiceOfEngine(app.speech.engine, speechVoiceId) ? speechVoiceId : "");
  /// 声の選択肢。先頭は「既定の声を使う」。選択中の声が一覧に無いときは、その ID を「現在の声」として足す。
  const speechVoiceOptions = $derived([
    { value: "", label: t("column_add_voice_default") },
    ...speechVoices.map((v) => ({ value: v.id, label: v.label })),
    ...(shownVoiceId && !speechVoices.some((v) => v.id === shownVoiceId) ? [{ value: shownVoiceId, label: t("column_add_voice_current", { id: shownVoiceId }) }] : []),
  ]);
  const speechShown = $derived(sourceType !== "notifications");
  const speechSettings = $derived<ColumnSpeechValue>({
    enabled: speechEnabled,
    speakAuthor,
    queueLimit: Number(queueLimit) || 5,
    voiceId: speechVoiceId,
  });

  // 声の選択肢は、エンジンが使えるときだけ取得する(失敗しても「既定の声を使う」だけで使える)。
  // 内蔵は取得済みの声、OS 標準は端末の声、外部は設定済みの URL のエンジンから。
  $effect(() => {
    if (!speechEnabled) return;
    const engine = app.speech.engine;
    if (engine === "external" && !app.speech.externalUrl) return;
    let cancelled = false;
    (engine === "voicevoxCore"
      ? commands.listSpeechCoreVoices()
      : engine === "os"
        ? commands.listOsSpeechVoices()
        : commands.listSpeechVoices(app.speech.externalUrl)
    )
      .then((r) => {
        if (!cancelled && r.status === "ok") speechVoices = r.data;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  });

  /// 読み上げの設定が変わっていれば保存する(通知設定の保存の直後に呼ぶ)。
  async function applySpeech(tabId: string, current: ColumnSpeechValue) {
    const next = speechSettings;
    if (
      next.enabled !== current.enabled ||
      next.speakAuthor !== current.speakAuthor ||
      next.queueLimit !== current.queueLimit ||
      next.voiceId !== current.voiceId
    ) {
      await app.setColumnSpeech(tabId, next);
    }
  }
  // 簡単モードで通知設定ブロックを出すソース(検索・ユーザ・タグはライブ更新が無い)。
  const guidedNotifyShown = $derived(sourceType !== "search" && sourceType !== "user" && sourceType !== "tag");
  // 通知音ピッカーが描画される条件。非表示の間は入力途中(未検証)の MML 下書きを保存しないため、元の値に戻す。
  const soundPickerShown = $derived(notifySound && (uiMode === "expert" || guidedNotifyShown));
  const effectiveSoundChoice = $derived(soundPickerShown ? notifySoundChoice : (edit?.notifySoundChoice ?? ""));
  let filterText = $state(edit?.filter.kind === "tql" ? edit.filter.value : "");
  let filterErr = $state<string | null>(null);
  let busy = $state(false);
  let submitErr = $state<string | null>(null);

  // List 選択時にアカウントのリストを取得
  $effect(() => {
    if (sourceType === "list" && accountId) {
      app
        .fetchUserLists(accountId)
        .then((l) => {
          lists = l;
          if (l.length > 0 && !l.some((x) => x.id === listId)) listId = l[0].id;
        })
        .catch((e) => (submitErr = String(e)));
    }
  });

  // Antenna 選択時にアンテナ一覧を取得
  $effect(() => {
    if (sourceType === "antenna" && accountId) {
      app
        .fetchAntennas(accountId)
        .then((l) => {
          antennas = l;
          if (l.length > 0 && !l.some((x) => x.id === antennaId)) antennaId = l[0].id;
        })
        .catch((e) => (submitErr = String(e)));
    }
  });

  // Channel 選択時にフォロー中チャンネル一覧を取得
  $effect(() => {
    if (sourceType === "channel" && accountId) {
      app
        .fetchChannels(accountId)
        .then((l) => {
          channels = l;
          if (l.length > 0 && !l.some((x) => x.id === channelId)) channelId = l[0].id;
        })
        .catch((e) => (submitErr = String(e)));
    }
  });

  // エキスパートモードではガイドモードのsourceType選択と関係なく、list/antenna/channelの
  // 実ID補完(TqlCompletionField)のため常にアカウントの一覧を取得しておく。
  // (ガイドモード用の上の3つのeffectと違い、id自動選択やエラー表示は行わない)
  $effect(() => {
    if (uiMode === "expert" && accountId) {
      app
        .fetchUserLists(accountId)
        .then((l) => {
          lists = l;
        })
        .catch(() => {});
      app
        .fetchAntennas(accountId)
        .then((l) => {
          antennas = l;
        })
        .catch(() => {});
      app
        .fetchChannels(accountId)
        .then((l) => {
          channels = l;
        })
        .catch(() => {});
    }
  });

  // User/Tag 以外は同期的に kind を組める。User は submit 時に acct を解決する。
  function buildKind(): ColumnKind | null {
    switch (sourceType) {
      case "list":
        return listId ? { type: "list", listId } : null;
      case "antenna":
        return antennaId ? { type: "antenna", antennaId } : null;
      case "channel":
        return channelId ? { type: "channel", channelId } : null;
      case "tag": {
        const t = tagText.trim().replace(/^#/, "");
        return t ? { type: "tag", tag: t } : null;
      }
      case "search":
        return searchQuery.trim() ? { type: "search", query: searchQuery.trim() } : null;
      case "user":
        return null; // submit 側で解決
      default:
        return { type: sourceType };
    }
  }

  function buildFilter(): FilterQuery {
    return filterText.trim()
      ? { kind: "tql", value: filterText.trim() }
      : { kind: "keywords", value: [] };
  }

  // TQL文字列リテラル用エスケープ（\ と " のみ。本家パーサの読み方に合わせる）
  function tqlStr(s: string): string {
    return `"${s.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;
  }

  // 現在の「簡単」モードの選択(ソース+フィルタ)から from/where 全文を組み立てる。
  // notifications は from 節に対応ソースが無いため null（エキスパートモードでは表現できない）。
  function sourceDsl(): string | null {
    switch (sourceType) {
      case "notifications":
        return null;
      case "list":
        return listId ? `list(${tqlStr(listId)})` : null;
      case "antenna":
        return antennaId ? `antenna(${tqlStr(antennaId)})` : null;
      case "channel":
        return channelId ? `channel(${tqlStr(channelId)})` : null;
      case "user": {
        const acct = userAcct.trim() || editUserId;
        return acct ? `user(${tqlStr(acct)})` : null;
      }
      case "tag": {
        const t = tagText.trim().replace(/^#/, "");
        return t ? `tag(${tqlStr(t)})` : null;
      }
      case "search":
        return searchQuery.trim() ? `search(${tqlStr(searchQuery.trim())})` : null;
      default:
        return sourceType; // home/local/hybrid/global
    }
  }

  function guidedToTql(): string {
    const src = sourceDsl();
    if (!src) return "";
    return filterText.trim() ? `from ${src} where ${filterText.trim()}` : `from ${src}`;
  }

  // 簡単→エキスパートへ切替た時、まだ何も書いていなければ今の選択内容を反映する
  // (ユーザが既にエキスパート欄へ書きかけている場合は上書きしない)。
  function switchToExpert() {
    uiMode = "expert";
    if (!tqlText.trim()) {
      const seeded = guidedToTql();
      if (seeded) {
        tqlText = seeded;
        void onTqlInput();
      }
    }
  }

  async function onFilterInput() {
    submitErr = null;
    if (!filterText.trim()) {
      filterErr = null;
      return;
    }
    filterErr = await app.validateFilter(buildFilter());
  }

  const missingMsg: Partial<Record<SrcType, () => string>> = {
    list: () => t("column_add_select_list"),
    antenna: () => t("column_add_select_antenna"),
    channel: () => t("common_select_channel"),
    tag: () => t("column_add_enter_tag"),
    search: () => t("column_add_enter_query"),
    user: () => t("column_add_enter_user"),
  };

  async function submit() {
    submitErr = null;
    if (!accountId) {
      submitErr = t("common_account_required");
      return;
    }
    if (uiMode === "expert") {
      if (tqlErr) return;
      if (!tqlText.trim()) {
        submitErr = t("column_add_enter_tql");
        return;
      }
      busy = true;
      try {
        const kind: ColumnKind = { type: "tql" };
        const filter: FilterQuery = { kind: "tql", value: tqlText.trim() };
        if (isEdit && edit) {
          await app.updateColumn(edit.id, kind, filter, name);
          await app.setColumnNotify(edit.id, notifyDesktop, notifySound, effectiveSoundChoice);
          await applySpeech(edit.id, edit.speech);
        } else {
          const tab = await app.addColumn(accountId, kind, filter, groupId ?? undefined, name);
          if (
            notifyDesktop !== tab.notifyDesktop ||
            notifySound !== tab.notifySound ||
            effectiveSoundChoice !== tab.notifySoundChoice
          ) {
            await app.setColumnNotify(tab.id, notifyDesktop, notifySound, effectiveSoundChoice);
          }
          await applySpeech(tab.id, tab.speech);
        }
        onclose();
      } catch (e) {
        submitErr = String(e);
      } finally {
        busy = false;
      }
      return;
    }
    if (filterErr) return;
    busy = true;
    try {
      let kind = buildKind();
      // User は acct を userId へ解決。編集時に acct 未入力なら元の userId を維持。
      if (sourceType === "user") {
        if (userAcct.trim()) {
          const u = await app.resolveUser(accountId, userAcct.trim());
          kind = { type: "user", userId: u.id };
        } else if (editUserId) {
          kind = { type: "user", userId: editUserId };
        } else {
          submitErr = missingMsg.user!();
          return;
        }
      }
      if (!kind) {
        submitErr = missingMsg[sourceType]?.() ?? t("column_add_input_incomplete");
        return;
      }
      if (isEdit && edit) {
        await app.updateColumn(edit.id, kind, buildFilter(), name);
        await app.setColumnNotify(edit.id, notifyDesktop, notifySound, effectiveSoundChoice);
        await applySpeech(edit.id, edit.speech);
      } else {
        const tab = await app.addColumn(accountId, kind, buildFilter(), groupId ?? undefined, name);
        // 既定値と異なる場合のみ追加で呼ぶ（既定は backend 側の add_column が設定済み）
        if (
          notifyDesktop !== tab.notifyDesktop ||
          notifySound !== tab.notifySound ||
          effectiveSoundChoice !== tab.notifySoundChoice
        ) {
          await app.setColumnNotify(tab.id, notifyDesktop, notifySound, effectiveSoundChoice);
        }
        await applySpeech(tab.id, tab.speech);
      }
      onclose();
    } catch (e) {
      submitErr = String(e);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet speechFields(showDetails: boolean)}
  {#if speechShown}
    <div class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_speech_heading")}</span>
      <label class="flex items-center gap-1.5 text-sm">
        <input type="checkbox" data-testid="speech-column-enabled" bind:checked={speechEnabled} disabled={!app.speech.enabled} /> {t("column_add_speech_enable")}
      </label>
      {#if !app.speech.enabled}
        <p class="m-0 text-xs text-muted-foreground">{t("column_add_speech_disabled_hint")}</p>
      {/if}
      {#if speechEnabled && showDetails}
        <label class="flex items-center gap-1.5 text-sm">
          <input type="checkbox" data-testid="speech-column-author" bind:checked={speakAuthor} /> {t("column_add_speech_author")}
        </label>
        <label class="flex items-center gap-1.5 text-sm">
          {t("column_add_speech_queue_limit")}
          <input
            type="number"
            min="1"
            max="20"
            data-testid="speech-column-limit"
            class="w-16 rounded-lg border border-border bg-muted px-2 py-1 font-[inherit] text-foreground"
            bind:value={queueLimit}
          />
        </label>
        <div class="flex flex-col gap-1 text-sm">
          <span class="text-muted-foreground">{t("column_add_speech_voice")}</span>
          <!-- OSネイティブの<select>は一覧をWebKitGTK/OSが描画してテーマが効かないため、Dropdownを使う(スタイルガイド)。 -->
          <Dropdown bind:value={() => shownVoiceId, (v) => (speechVoiceId = v)} options={speechVoiceOptions} testid="speech-column-voice" />
        </div>
      {/if}
    </div>
  {/if}
{/snippet}

<Modal title={isEdit ? t("column_add_title_edit") : groupId ? t("column_tab_add") : t("column_add_title")} {onclose}>
  <div class="mb-2.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("column_add_input_mode")}</span>
    <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
      <button
        type="button"
        class={uiMode === "guided"
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground"}
        onclick={() => (uiMode = "guided")}
      >{t("common_mode_simple")}</button>
      <button
        type="button"
        class={uiMode === "expert"
          ? "bg-primary px-3.5 py-1.5 text-sm text-primary-foreground"
          : "bg-muted px-3.5 py-1.5 text-sm text-foreground"}
        onclick={switchToExpert}
      >{t("common_mode_expert")}</button>
    </div>
  </div>

  <div class="mb-2.5 flex flex-col gap-1 text-sm" data-testid="add-column-account-select">
    <span class="text-muted-foreground">{isEdit ? t("column_add_account_fixed") : t("common_account")}</span>
    <AccountSelect bind:value={accountId} accounts={app.accounts} showLabel disabled={isEdit} />
  </div>

  <label class="mb-2.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("column_add_name_label")}</span>
    <input
      class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
      placeholder={edit?.title ?? t("column_add_name_auto")}
      bind:value={name}
      data-testid="add-column-name-input"
    />
  </label>

  {#if uiMode === "expert"}
    <label class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_tql_label")}</span>
      <TqlCompletionField
        mode="query"
        bind:value={tqlText}
        rows={4}
        placeholder='from home, list("...") where has_files && !cw'
        invalid={!!tqlErr}
        oninput={onTqlInput}
        testid="add-column-tql-textarea"
        {lists}
        {antennas}
        {channels}
      />
    </label>
    {#if tqlErr}<p class="mb-0 mt-2 text-sm text-destructive break-words">{t("common_tql_error", { message: tqlErr })}</p>{/if}
    <p class="mb-2 mt-0 text-xs text-muted-foreground">
      {t("column_add_sources_before")} <code class="rounded bg-accent px-1">home</code> / <code class="rounded bg-accent px-1">local</code> / <code class="rounded bg-accent px-1">hybrid</code> / <code class="rounded bg-accent px-1">global</code> /
      <code class="rounded bg-accent px-1">list("id")</code> / <code class="rounded bg-accent px-1">antenna("id")</code> / <code class="rounded bg-accent px-1">channel("id")</code> /
      <code class="rounded bg-accent px-1">user("@acct")</code> / <code class="rounded bg-accent px-1">tag("name")</code> / <code class="rounded bg-accent px-1">search("q")</code> /
      <code class="rounded bg-accent px-1">cache</code>{t("column_add_sources_after")}
    </p>
  {/if}

  {#if uiMode === "guided"}
  <div class="mb-2.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("column_add_source_label")}</span>
    <Dropdown bind:value={sourceType} options={srcOptions.map((s) => ({ value: s.v, label: s.label }))} testid="add-column-source-select" />
  </div>

  {#if sourceType === "list"}
    <div class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_list_label")}</span>
      {#if lists.length > 0}
        <Dropdown bind:value={listId} options={lists.map((l) => ({ value: l.id, label: l.name || l.id }))} />
      {:else}
        <span class="text-xs text-muted-foreground">{t("column_add_list_empty")}</span>
      {/if}
    </div>
  {/if}

  {#if sourceType === "antenna"}
    <div class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("common_antenna")}</span>
      {#if antennas.length > 0}
        <Dropdown bind:value={antennaId} options={antennas.map((a) => ({ value: a.id, label: a.name || a.id }))} />
      {:else}
        <span class="text-xs text-muted-foreground">{t("column_add_antenna_empty")}</span>
      {/if}
    </div>
  {/if}

  {#if sourceType === "channel"}
    <div class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_channel_label")}</span>
      {#if channels.length > 0}
        <Dropdown bind:value={channelId} options={channels.map((c) => ({ value: c.id, label: c.name || c.id }))} />
      {:else}
        <span class="text-xs text-muted-foreground">{t("common_channels_empty")}</span>
      {/if}
    </div>
  {/if}

  {#if sourceType === "user"}
    <label class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_user_label")}</span>
      <input
        class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
        placeholder={editUserId ? t("column_add_user_keep") : "@alice@misskey.example"}
        bind:value={userAcct}
      />
    </label>
  {/if}

  {#if sourceType === "tag"}
    <label class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_tag_label")}</span>
      <input
        class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
        placeholder="misskey"
        bind:value={tagText}
      />
    </label>
  {/if}

  {#if sourceType === "search"}
    <label class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_query_label")}</span>
      <input
        class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
        placeholder={t("column_add_query_placeholder")}
        bind:value={searchQuery}
      />
    </label>
  {/if}

  {#if guidedNotifyShown}
    <div class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_notify_heading")}</span>
      <label class="flex items-center gap-1.5 text-sm"><input type="checkbox" bind:checked={notifyDesktop} /> {t("column_add_notify_desktop")}</label>
      <label class="flex items-center gap-1.5 text-sm"><input type="checkbox" bind:checked={notifySound} /> {t("column_add_notify_sound")}</label>
    </div>
    {#if notifySound}
      <div class="mb-2.5 flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">{t("column_add_notify_sound_kind")}</span>
        <SoundChoicePicker bind:value={notifySoundChoice} allowInherit onvalidity={(v) => (soundInvalid = v)} />
      </div>
    {/if}
    <p class="mb-2 mt-0 text-xs text-muted-foreground">
      {sourceType === "notifications" ? t("column_add_notify_fires_column") : t("column_add_notify_fires_tab")}
    </p>
    {@render speechFields(false)}
  {:else}
    <p class="mb-2 mt-0 text-xs text-muted-foreground">{t("column_add_notify_unsupported")}</p>
  {/if}

  {#if sourceType !== "notifications"}
    <label class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_filter_label")}</span>
      <TqlCompletionField
        mode="predicate"
        bind:value={filterText}
        placeholder={t("column_add_filter_placeholder")}
        invalid={!!filterErr}
        oninput={onFilterInput}
      />
    </label>
    <p class="mb-2 mt-0 text-xs text-muted-foreground">
      {t("column_add_examples")} <code class="rounded bg-accent px-1">has_files</code> / <code class="rounded bg-accent px-1">!bot && local</code> /
      <code class="rounded bg-accent px-1">reactions &gt;= 10</code> / <code class="rounded bg-accent px-1">text -&gt; "rust"</code>
    </p>
    {#if filterErr}<p class="mb-0 mt-2 text-sm text-destructive break-words">{t("common_tql_error", { message: filterErr })}</p>{/if}
  {/if}
  {/if}

  {#if uiMode === "expert"}
    <div class="mb-2.5 flex flex-col gap-1 text-sm">
      <span class="text-muted-foreground">{t("column_add_notify_heading")}</span>
      <label class="flex items-center gap-1.5 text-sm"><input type="checkbox" bind:checked={notifyDesktop} /> {t("column_add_notify_desktop")}</label>
      <label class="flex items-center gap-1.5 text-sm"><input type="checkbox" bind:checked={notifySound} /> {t("column_add_notify_sound")}</label>
    </div>
    {#if notifySound}
      <div class="mb-2.5 flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">{t("column_add_notify_sound_kind")}</span>
        <SoundChoicePicker bind:value={notifySoundChoice} allowInherit onvalidity={(v) => (soundInvalid = v)} />
      </div>
    {/if}
    <p class="mb-2 mt-0 text-xs text-muted-foreground">{t("column_add_notify_fires_expert")}</p>
    {@render speechFields(true)}
  {/if}

  <div class="mt-1.5 flex justify-end">
    <Button disabled={busy || !!filterErr || !!tqlErr || soundInvalid} onclick={submit} data-testid="add-column-submit">
      {busy ? (isEdit ? t("common_saving") : t("column_add_creating")) : isEdit ? t("common_save") : t("common_add")}
    </Button>
  </div>
  {#if submitErr}<p class="mb-0 mt-2 text-sm text-destructive break-words">{submitErr}</p>{/if}
</Modal>
