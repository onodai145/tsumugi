<script lang="ts">
  import { AppError } from "../lib/ipc";
  import { t } from "../lib/i18n";
  import { onDestroy, untrack } from "svelte";
  import type { Note } from "../bindings/tauri.gen";
  import Mfm from "../render/Mfm.svelte";
  import MediaGrid from "../render/MediaGrid.svelte";
  import UrlPreviewCard from "../render/UrlPreviewCard.svelte";
  import CustomEmoji from "../render/CustomEmoji.svelte";
  import UnicodeEmoji from "../render/UnicodeEmoji.svelte";
  import ReactionPicker from "../input/ReactionPicker.svelte";
  import NoteMenu from "./NoteMenu.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import ReactionUsersPopover from "./ReactionUsersPopover.svelte";
  import Avatar from "./Avatar.svelte";
  import ReplyTargetCard from "./ReplyTargetCard.svelte";
  import Self from "./NoteCard.svelte";
  import { relativeTime } from "../lib/time";
  import { readableTextColor, isValidHexColor } from "../lib/color";
  import { acct, displayName } from "../lib/userDisplay";
  import { app } from "../lib/store.svelte";
  import { isLocalTranslateEngine } from "../lib/translateLang";
  import { extractPreviewUrls } from "../lib/extractPreviewUrls";
  import { reactionEmoji, isRemoteCustomEmoji, proxiedEmojiMap } from "../lib/emoji";
  import { isCustomEmojiKey, customEmojiPinKey, parseCustomEmojiPinKey } from "../lib/emojiKey";
  import { handleNyaizeCopy } from "../lib/nyaizeCopy";
  import { effectiveIsCat } from "../lib/catMode";
  import { Reply, Repeat2, Quote, SmilePlus, Globe, House, Lock, Mail, MoreHorizontal } from "@lucide/svelte";
  import { openProfile } from "../lib/profileModal.svelte";
  import { clampMenuTop, placeReactionPicker, visibleBottom, watchInsets } from "../lib/popoverPosition";
  import { formatDateTime } from "../lib/format";
  import { closeOnBack } from "../lib/closeOnBack";

  // ノートは content-visibility:auto で contain され fixed の包含ブロック＆クリップ源に
  // なるため、ピッカーは body 直下へ portal して封じ込めを脱出させる。
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  // accountId があれば操作ボタンを出す（引用ネスト時は undefined = 表示のみ）
  // tabId/selected はトップレベル表示時のみ（キーボード選択のハイライト/スクロール用）
  // selectionMoveSeq は矢印キー選択移動(TabView.selectionMoveSeq)専用の世代カウンタ。
  // これが変化した時だけスクロールする(Issue #363: タブ再表示による意図しないスクロール防止)。
  // emojiAccountId は絵文字解決専用（操作性に影響しない）。未指定なら accountId を使う。
  let {
    note,
    quoted = false,
    showActions,
    hideReactions = false,
    hideActionBanner = false,
    showReplyCard = false,
    accountId,
    emojiAccountId,
    tabId,
    selected = false,
    selectionMoveSeq = 0,
  }: {
    note: Note;
    quoted?: boolean;
    showActions?: boolean;
    hideReactions?: boolean;
    hideActionBanner?: boolean;
    showReplyCard?: boolean;
    accountId?: string;
    emojiAccountId?: string;
    tabId?: string;
    selected?: boolean;
    selectionMoveSeq?: number;
  } = $props();

  // 純粋Renote（本文なし＋renote先あり）は「誰が」を出して中身を委譲
  const isPureRenote = $derived(!note.text && !!note.renote);
  const inner = $derived(isPureRenote ? note.renote! : note);

  // 返信先の表示(Issue #287)。showReplyCard が真で返信先(reply)があればカラム/通知用の
  // アバター付きカード(ReplyTargetCard)、それ以外は従来の「↩ 返信」だけを出す。
  const replyTarget = $derived(inner.reply ?? null);

  // app.now（Issue #256、5秒ごとに更新される共有tick）を依存として読むことで、
  // 時間経過に合わせて相対時刻表示を再計算させる。
  const displayTime = $derived.by(() => {
    app.now;
    return relativeTime(inner.createdAt);
  });

  // quoted はスタイリング(コンパクト表示)専用。アクション表示可否は showActions で制御し、
  // 未指定時は従来通り !quoted にフォールバックする。
  const effectiveShowActions = $derived(showActions ?? !quoted);

  const emojiAcct = $derived(emojiAccountId ?? accountId);
  const instanceHost = $derived(
    emojiAcct ? app.accounts.find((a) => a.id === emojiAcct)?.host : undefined,
  );
  // Instance Ticker（Issue #103）: リモートユーザーは note.user.instance をそのまま使う。
  // ローカルユーザーは mode="always" のときだけ、閲覧中アカウントの instance を使う
  // （accountId ではなく emojiAcct を使うのは、引用Renote内側のSelfが accountId を
  // 渡さないため。emojiAcct は同じ理由で既存の絵文字プロキシ解決にも使われている）。
  const ticker = $derived.by(() => {
    const mode = app.ui.instanceTicker ?? "remote";
    if (mode === "off") return null;
    if (inner.user.instance) return inner.user.instance;
    if (inner.user.host === null) {
      if (mode !== "always") return null;
      const acc = emojiAcct ? app.accounts.find((a) => a.id === emojiAcct) : undefined;
      return acc?.instance ?? null;
    }
    // リモートユーザーだが instance（名称/アイコン/テーマ色）が無い。Instance Ticker
    // 実装前にキャッシュされたノート等、payloadにこのフィールドが無いまま保存された
    // ケースがある（キャッシュは再取得されるまで古いスキーマのまま残る）。host名だけの
    // 簡素な表示にフォールバックし、リモート発であること自体は分かるようにする。
    return { name: inner.user.host, iconUrl: null, themeColor: null };
  });
  const tickerLabel = $derived(ticker?.name ?? (inner.user.host ?? instanceHost ?? ""));
  // 低帯域幅モード(Issue #591)では、リモートノートごとのインスタンスアイコンも取得しない(ラベルだけを出す)。
  const showTickerIcon = $derived(!!ticker?.iconUrl && !(app.ui.lowBandwidth ?? false));
  // themeColor はリモートインスタンス管理者が任意設定できる値なので、hexカラーリテラルと
  // して妥当な場合のみ style へ渡す。不正な値は themeColor 不在時と同じ表示にフォールバック。
  const safeTickerThemeColor = $derived(
    ticker?.themeColor && isValidHexColor(ticker.themeColor) ? ticker.themeColor : undefined,
  );
  // 絵文字 name->url: ローカル絵文字（閲覧インスタンス、既にhome instance配信なのでそのまま）を
  // フォールバックに、note.emojis（リモート＋リアクション絵文字、生URLなのでプロキシ変換）を
  // 上書きで重ねる。
  const emojiMap = $derived(
    emojiAcct
      ? { ...app.localEmojiUrls(emojiAcct), ...proxiedEmojiMap(inner.emojis, instanceHost) }
      : inner.emojis,
  );

  // 返信先プレビュー本文用(Issue #287)。本文の emojiMap と同様、閲覧インスタンスのローカル絵文字をフォールバックにして重ねる。
  const replyEmojiMap = $derived(
    emojiAcct
      ? { ...app.localEmojiUrls(emojiAcct), ...proxiedEmojiMap(replyTarget?.emojis, instanceHost) }
      : (replyTarget?.emojis ?? {}),
  );

  // MFM再パースは本文変更時のみ行いたいため、リアクション更新等の無関係な再レンダリングで
  // inner が変わるたびに走らないよう $derived に切り出す(urlPreviewEnabled判定も含める)。
  const previewUrls = $derived(
    (app.ui.urlPreviewEnabled ?? true) ? extractPreviewUrls(inner.text ?? "") : [],
  );

  // リアクションピッカーは store 管理（マウス/キーボードで一元化・同時に1つだけ開く）。
  // 同じノートがRenote直後の並列表示や複数カラムで重複して描画されうるため、
  // noteId一致だけでなく自インスタンス固有トークン（マウス）/ tabId+selected（キーボード）
  // でも一致を確認し、開いた側のインスタンスだけに表示する。
  const myToken = { kind: "instance" as const, id: crypto.randomUUID() };
  const showPicker = $derived.by(() => {
    const p = app.reactPicker;
    if (!p || p.noteId !== inner.id) return false;
    if (p.token.kind === "instance") return p.token.id === myToken.id;
    return tabId !== undefined && p.token.tabId === tabId && selected;
  });
  function togglePicker() {
    noteMenuOpen = false;
    app.reactPicker = showPicker ? null : { noteId: inner.id, token: myToken };
  }

  // ピッカーは position:fixed でスクロール領域(.notes の overflow)を脱出させる。
  // ボタン位置から算出し、上下スペースを見て開く向きを決めビューポート内にクランプ。
  // （キーボード起動でも $effect で計算されるよう showPicker に依存）
  let pickerBtn = $state<HTMLElement | null>(null);
  let pickerPos = $state<ReturnType<typeof placeReactionPicker> | null>(null);
  $effect(() => {
    if (!showPicker || !pickerBtn) return;
    const btn = pickerBtn;
    const place = () => (pickerPos = placeReactionPicker(btn.getBoundingClientRect(), "start", 6));
    place();
    // 検索欄をタップすると、開いた後にキーボードが出る。
    return watchInsets(place);
  });

  function react(reaction: string) {
    app.reactPicker = null;
    if (accountId) {
      const wasMine = inner.myReaction === reaction;
      void app.toggleReaction(accountId, inner.id, reaction, inner);
      if (!wasMine) {
        const host = app.accounts.find((a) => a.id === accountId)?.host;
        const stored =
          isCustomEmojiKey(reaction) && host
            ? customEmojiPinKey(parseCustomEmojiPinKey(reaction).name, host)
            : reaction;
        void app.recordEmojiUsage(stored);
      }
    }
  }

  // ノートメニュー(お気に入り/クリップ)。リアクションピッカーと同じ position:fixed
  // portal パターンで .notes の overflow クリップを脱出させる。
  let noteMenuOpen = $state(false);
  let noteMenuBtn = $state<HTMLElement | null>(null);
  let noteMenuPos = $state<{ left: number; top: number } | null>(null);
  let noteMenuH = $state(0);
  const MENU_W = 200;
  $effect(() => {
    if (!noteMenuOpen || !noteMenuBtn) return;
    const r = noteMenuBtn.getBoundingClientRect();
    const left = Math.min(Math.max(8, r.right - MENU_W), window.innerWidth - MENU_W - 8);
    noteMenuPos = { left, top: r.bottom + 6 };
  });

  // 本文が長すぎる場合に折りたたむ(Issue #252)。文字数のみで判定し、改行数は見ない。
  // サロゲートペア(絵文字等)を1文字として数えるためスプレッド展開でカウントする。
  const TEXT_COLLAPSE_THRESHOLD = 300;
  const isLongText = $derived(!!inner.text && [...inner.text].length > TEXT_COLLAPSE_THRESHOLD);
  // 一度展開したら畳み直す操作は提供しない(CWのトグルと違い往復させる必要性が薄いため)。
  let textExpanded = $state(false);

  // 投票済み(multiple=falseは1択でもう投票不可)・期限切れなら投票不可。
  const pollExpired = $derived(!!inner.poll?.expiresAt && inner.poll.expiresAt * 1000 < Date.now());
  const pollAlreadyVoted = $derived(!inner.poll?.multiple && !!inner.poll?.choices.some((c) => c.isVoted));
  // 投票は取り消せない(Misskeyに取消APIが無い)ので、必ず確認してから送信する。
  let confirmChoice = $state<number | null>(null);
  function requestVote(choice: number) {
    if (!accountId || !inner.poll) return;
    if (pollExpired || pollAlreadyVoted || inner.poll.choices[choice].isVoted) return;
    confirmChoice = choice;
  }
  function confirmVote() {
    if (confirmChoice === null || !accountId) return;
    void app.votePoll(accountId, inner.id, confirmChoice);
    confirmChoice = null;
  }
  // 連打対策: リクエスト完了を待つだけだとIPCが速く人間の連打間隔より早く終わってしまうため、
  // クリックのたびに一定時間はボタンを無効化するクールダウンを設ける。
  const RENOTE_COOLDOWN_MS = 3000;
  let renoteBusy = $state(false);
  let renoteCooldownTimer: ReturnType<typeof setTimeout> | null = null;
  onDestroy(() => {
    if (renoteCooldownTimer) clearTimeout(renoteCooldownTimer);
  });
  function doRenote() {
    if (!accountId || renoteBusy) return;
    renoteBusy = true;
    void app.renote(accountId, inner.id);
    renoteCooldownTimer = setTimeout(() => {
      renoteBusy = false;
      renoteCooldownTimer = null;
    }, RENOTE_COOLDOWN_MS);
  }

  // リアクション/Renoteの「誰が」ポップオーバー。ホバーで表示、150msのin/outディレイで
  // ボタン→ポップオーバー間のマウス移動中に消えないようにする。
  type HoverTarget = { kind: "reaction"; key: string } | { kind: "renote" };
  let hoverTarget = $state<HoverTarget | null>(null);
  let hoverBtn = $state<HTMLElement | null>(null);
  let hoverShowTimer: ReturnType<typeof setTimeout> | null = null;
  let hoverHideTimer: ReturnType<typeof setTimeout> | null = null;
  const POPOVER_W = 240;

  function enterHover(target: HoverTarget, btn: HTMLElement) {
    if (!accountId) return;
    if (hoverHideTimer) {
      clearTimeout(hoverHideTimer);
      hoverHideTimer = null;
    }
    if (hoverShowTimer) clearTimeout(hoverShowTimer);
    hoverShowTimer = setTimeout(() => {
      hoverTarget = target;
      hoverBtn = btn;
    }, 150);
  }
  function leaveHover() {
    if (hoverShowTimer) {
      clearTimeout(hoverShowTimer);
      hoverShowTimer = null;
    }
    hoverHideTimer = setTimeout(() => {
      hoverTarget = null;
      hoverBtn = null;
    }, 150);
  }
  function keepHover() {
    if (hoverHideTimer) {
      clearTimeout(hoverHideTimer);
      hoverHideTimer = null;
    }
  }
  // モバイルの戻る操作で一覧を閉じる(Issue #825)。待っている表示も取り消す。
  function closeHover() {
    if (hoverShowTimer) clearTimeout(hoverShowTimer);
    keepHover();
    hoverShowTimer = null;
    hoverTarget = null;
    hoverBtn = null;
  }

  let hoverPos = $state<{ left: number; top: number } | null>(null);
  $effect(() => {
    if (!hoverTarget || !hoverBtn) {
      hoverPos = null;
      return;
    }
    const r = hoverBtn.getBoundingClientRect();
    const left = Math.min(Math.max(8, r.left), window.innerWidth - POPOVER_W - 8);
    hoverPos = { left, top: r.bottom + 10 };
  });

  // キーボード選択中はスクロールで見える位置へ。selectionMoveSeqが変化した時だけ
  // 発火させる(タブ切替の再マウント/モバイルのrole変化ではselectionMoveSeqが
  // 変わらないため、意図しない自動スクロールを起こさない／Issue #363)。
  let el = $state<HTMLElement | null>(null);
  let lastSeenSelectionMoveSeq = untrack(() => selectionMoveSeq);
  $effect(() => {
    if (selected && el && selectionMoveSeq !== lastSeenSelectionMoveSeq) {
      el.scrollIntoView({ block: "nearest" });
    }
    lastSeenSelectionMoveSeq = selectionMoveSeq;
  });

  let cwOpen = $state(false);

  type TranslateErrorKind =
    | "unavailable"
    | "modelNotReady"
    | "tooLong"
    | "langUnsupported"
    | "localUnsupported"
    | "other";
  type TranslationState =
    | { status: "loading" }
    | { status: "done"; sourceLang: string | null; text: string; local: boolean }
    | { status: "empty" }
    | { status: "error"; kind: TranslateErrorKind };

  // ローカル翻訳(#603)は Rust のコードで、サーバー翻訳(#440)は Error::Api の文言で区別する。
  function translateErrorKind(e: unknown): TranslateErrorKind {
    switch (e instanceof AppError ? e.code : undefined) {
      case "translateModelNotReady":
        return "modelNotReady";
      case "translateTextTooLong":
        return "tooLong";
      case "translateLangUnsupported":
        return "langUnsupported";
      case "translateUnsupported":
        return "localUnsupported";
    }
    return String(e).includes("UNAVAILABLE") ? "unavailable" : "other";
  }
  const TRANSLATE_ERROR_TEXT: Record<TranslateErrorKind, () => string> = {
    unavailable: () => t("note_translate_unavailable"),
    modelNotReady: () => t("note_translate_model_not_ready"),
    tooLong: () => t("note_translate_too_long"),
    langUnsupported: () => t("note_translate_lang_unsupported"),
    localUnsupported: () => t("note_translate_local_unsupported"),
    other: () => t("note_translate_failed"),
  };
  let translation = $state<TranslationState | null>(null);
  // 翻訳の読み込み中にノートが入れ替わっても古い結果を出さないための世代番号。
  let translateSeq = 0;
  // 仮想リスト等で別のノートに使い回されたら、翻訳ブロックを破棄する。`inner` そのものではなく
  // id(プリミティブ)を購読する: リアクション更新などで同じidの新しいNoteオブジェクトに
  // 差し替わっても、表示中の翻訳を消さないため。
  const innerId = $derived(inner.id);
  $effect(() => {
    void innerId;
    translateSeq++;
    translation = null;
  });

  async function startTranslate() {
    if (!accountId) return;
    const seq = ++translateSeq;
    // 翻訳中に設定が切り替わっても、この翻訳を始めたときのエンジンで表示する。
    const local = isLocalTranslateEngine(app.ui.translateEngine);
    translation = { status: "loading" };
    try {
      const r = await app.translateNote(accountId, inner.id, inner.text ?? "");
      if (seq !== translateSeq) return;
      translation = r
        ? { status: "done", sourceLang: r.sourceLang ?? null, text: r.text, local }
        : { status: "empty" };
    } catch (e) {
      if (seq !== translateSeq) return;
      translation = { status: "error", kind: translateErrorKind(e) };
    }
  }
  const VIS_ICON = { public: Globe, home: House, followers: Lock, specified: Mail } as const;
  const VIS_LABEL = {
    public: () => t("common_visibility_public"),
    home: () => t("common_visibility_home"),
    followers: () => t("common_visibility_followers"),
    specified: () => t("common_visibility_specified"),
  } as const;
  // reactions: { key: count } を件数降順に
  const reactionList = $derived(
    Object.entries(inner.reactions).sort((a, b) => b[1] - a[1]),
  );

  // 本家準拠(use-note.ts canRenote): public/home は誰でも可、followers は本人のみ、
  // specified(ダイレクト) は不可。RN/引用ボタンはこの条件を満たす時だけ表示する。
  const canRenote = $derived.by(() => {
    if (inner.visibility === "public" || inner.visibility === "home") return true;
    if (inner.visibility === "followers") {
      const acc = accountId ? app.accounts.find((a) => a.id === accountId) : undefined;
      return !!acc && acc.userId === inner.user.id;
    }
    return false;
  });

</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<article
  class={quoted
    ? "select-none rounded-sm border border-border px-[7px] py-[5px] mt-1.5 [-webkit-user-select:none] [content-visibility:visible]"
    : selected
      ? "selected select-none border-b border-border px-[9px] py-1.5 [-webkit-user-select:none] [content-visibility:auto] [contain-intrinsic-size:auto_92px]"
      : "select-none border-b border-border px-[9px] py-1.5 [-webkit-user-select:none] [content-visibility:auto] [contain-intrinsic-size:auto_92px]"}
  bind:this={el}
  onclick={tabId ? () => app.selectNote(tabId, note.id) : undefined}
>
  {#if isPureRenote && !hideActionBanner}
    <div class="mb-0.5 inline-flex items-center gap-1 text-xs text-[var(--success)]">
      <Repeat2 size={12} /> <Mfm
        text={displayName(note.user)}
        emojis={proxiedEmojiMap(note.user.emojis, instanceHost)}
        simple
      /> {t("note_renoted_after")}
    </div>
  {/if}
  {#if showReplyCard && inner.replyId && replyTarget}
    <ReplyTargetCard note={replyTarget} {accountId} emojiMap={replyEmojiMap} {instanceHost} />
  {:else if inner.replyId && !hideActionBanner}
    <div class="mb-0.5 inline-flex items-center gap-1 text-xs text-[var(--info)]">
      <Reply size={12} /> {t("common_reply")}
    </div>
  {/if}

  <div class="flex gap-[7px]">
    <Avatar isCat={inner.user.isCat} avatarBlurhash={inner.user.avatarBlurhash} deferInLowBandwidth class="h-[34px] w-[34px] flex-none">
      {#if inner.user.avatarUrl}
        <img
          class="h-full w-full rounded-[var(--avatar-radius,20%)] object-cover"
          data-testid="note-avatar"
          src={inner.user.avatarUrl}
          alt=""
          loading="lazy"
          onclick={() => openProfile({ userId: inner.user.id }, accountId)}
          style="cursor: pointer"
        />
      {:else}
        <!-- role="button"だがButtonプリミティブ非経由のため、キーボードフォーカス時の視認性を
             Buttonのfocus-visibleパターン（スタイルガイド§7、border-ringは無枠のため省略）で個別に補う -->
        <div
          class="avatar h-full w-full rounded-[var(--avatar-radius,20%)] outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          data-testid="note-avatar"
          onclick={() => openProfile({ userId: inner.user.id }, accountId)}
          role="button"
          tabindex="0"
          onkeydown={(e) => e.key === "Enter" && openProfile({ userId: inner.user.id }, accountId)}
        ></div>
      {/if}
    </Avatar>
    <div class="min-w-0 flex-1">
      <header class="flex flex-wrap items-baseline gap-[5px]">
        <span
          class="rounded-sm text-sm font-semibold outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          data-testid="note-name"
          onclick={() => openProfile({ userId: inner.user.id }, accountId)}
          role="button"
          tabindex="0"
          onkeydown={(e) => e.key === "Enter" && openProfile({ userId: inner.user.id }, accountId)}
          style="cursor: pointer"
        ><Mfm
          text={displayName(inner.user)}
          emojis={proxiedEmojiMap(inner.user.emojis, instanceHost)}
          simple
        /></span>
        <span
          class="rounded-sm text-xs text-muted-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          data-testid="note-acct"
          onclick={() => openProfile({ userId: inner.user.id }, accountId)}
          role="button"
          tabindex="0"
          onkeydown={(e) => e.key === "Enter" && openProfile({ userId: inner.user.id }, accountId)}
          style="cursor: pointer"
        >{acct(inner.user)}</span>
        <span class="ml-auto text-xs text-muted-foreground" title={formatDateTime(new Date(inner.createdAt * 1000))}>
          {displayTime}
        </span>
        {#if inner.visibility !== "public"}
          {@const VisIcon = VIS_ICON[inner.visibility]}
          <span class="inline-flex items-center rounded-sm border border-border p-0.5 text-xs text-muted-foreground" title={VIS_LABEL[inner.visibility]()}><VisIcon size={12} /></span>
        {/if}
      </header>

      {#if ticker && (safeTickerThemeColor || ticker.iconUrl || tickerLabel)}
        <div
          class="mt-1 flex w-full items-stretch gap-1 overflow-hidden rounded-sm text-xs"
          data-testid="note-instance-ticker"
          style={`background:linear-gradient(90deg, ${safeTickerThemeColor ?? "var(--color-muted)"}, transparent);${safeTickerThemeColor ? `color:${readableTextColor(safeTickerThemeColor)}` : ""}`}
          class:text-muted-foreground={!safeTickerThemeColor}
          class:px-1.5={!showTickerIcon}
        >
          {#if showTickerIcon}
            <img src={ticker.iconUrl} alt="" class="w-4 flex-none object-cover" />
          {/if}
          <span class="overflow-hidden py-0.5 pr-1.5 text-ellipsis whitespace-nowrap" class:pl-1.5={!showTickerIcon}>{tickerLabel}</span>
        </div>
      {/if}

      {#if inner.cw}
        <div class="mt-0.5">
          <span class="text-sm [-webkit-user-select:text] select-text" oncopy={handleNyaizeCopy}><Mfm text={inner.cw} emojis={emojiMap} nyaize={effectiveIsCat(inner.user.isCat)} /></span>
          <button type="button" class="cw-toggle ml-2 rounded-md border border-border px-2 py-px text-sm text-foreground" onclick={() => (cwOpen = !cwOpen)}>
            {cwOpen ? t("note_cw_hide") : t("note_cw_show")}
          </button>
        </div>
      {/if}

      {#if !inner.cw || cwOpen}
        {#if inner.text}
          <div class="relative">
            <div
              class={isLongText && !textExpanded
                ? "note-text-collapsed mt-px overflow-hidden whitespace-pre-wrap break-words text-sm leading-[1.42] [-webkit-user-select:text] select-text"
                : "mt-px whitespace-pre-wrap break-words text-sm leading-[1.42] [-webkit-user-select:text] select-text"}
              data-testid="note-text"
              oncopy={handleNyaizeCopy}
            ><Mfm text={inner.text} emojis={emojiMap} nyaize={effectiveIsCat(inner.user.isCat)} /></div>
            {#if isLongText && !textExpanded}
              <div class="note-text-fade pointer-events-none absolute inset-x-0 bottom-0 h-10"></div>
              <div class="absolute inset-x-0 bottom-0 flex justify-center pb-0.5">
                <button
                  type="button"
                  class="cw-toggle rounded-md border border-border px-2 py-px text-sm text-foreground"
                  data-testid="note-text-expand"
                  onclick={() => (textExpanded = true)}
                >
                  {t("note_show_more")}
                </button>
              </div>
            {/if}
          </div>
        {/if}
        {#if translation}
          <div class="mt-1 rounded-md border border-border bg-muted/50 px-2 py-1.5 text-sm" data-testid="note-translation">
            {#if translation.status === "loading"}
              <span class="text-muted-foreground">{t("note_translating")}</span>
            {:else if translation.status === "done"}
              <div class="mb-0.5 text-xs text-muted-foreground">{translation.local ? t("note_translate_plamo") : translation.sourceLang ? t("note_translated_from", { lang: translation.sourceLang }) : t("note_translate")}</div>
              <div class="whitespace-pre-wrap break-words leading-[1.42] [-webkit-user-select:text] select-text">{translation.text}</div>
            {:else if translation.status === "empty"}
              <span class="text-muted-foreground">{t("note_translation_empty")}</span>
            {:else}
              <span class="text-destructive">{TRANSLATE_ERROR_TEXT[translation.kind]()}</span>
            {/if}
            {#if translation.status !== "loading"}
              <div class="mt-1">
                <button type="button" class="cw-toggle rounded-md border border-border px-2 py-px text-sm text-foreground" onclick={() => (translation = null)}>{t("note_translation_close")}</button>
              </div>
            {/if}
          </div>
        {/if}
        {#if inner.files.length > 0}
          <MediaGrid files={inner.files} />
        {/if}
        {#each previewUrls as previewUrl (previewUrl)}
          <UrlPreviewCard url={previewUrl} {instanceHost} />
        {/each}
        {#if inner.poll}
          <div class="mt-2 flex flex-col gap-1">
            {#each inner.poll.choices as choice, i}
              <button
                type="button"
                class={choice.isVoted
                  ? "poll-choice flex w-full items-center justify-between rounded-md px-2 py-[5px] text-left font-[inherit] text-sm text-foreground outline outline-1 outline-primary disabled:cursor-default"
                  : "poll-choice flex w-full items-center justify-between rounded-md px-2 py-[5px] text-left font-[inherit] text-sm text-foreground disabled:cursor-default"}
                disabled={!accountId || pollExpired || pollAlreadyVoted || choice.isVoted}
                onclick={() => requestVote(i)}
              >
                <span>{choice.text}</span>
                <span>{choice.votes}</span>
              </button>
            {/each}
          </div>
          {#if pollExpired}
            <p class="mt-1 mb-0 text-sm text-muted-foreground">{t("note_poll_closed")}</p>
          {/if}
          {#if confirmChoice !== null}
            <ConfirmDialog
              title={t("note_poll_confirm_title")}
              message={t("note_poll_confirm", { choice: inner.poll.choices[confirmChoice].text })}
              confirmLabel={t("note_poll_vote")}
              onConfirm={confirmVote}
              onCancel={() => (confirmChoice = null)}
            />
          {/if}
        {/if}
        {#if inner.text && inner.renote}
          <Self note={inner.renote} quoted={true} hideReactions emojiAccountId={emojiAcct} />
        {/if}
      {/if}

      {#if !hideReactions && reactionList.length > 0}
        <div class="mt-2 flex flex-wrap gap-[5px]">
          {#each reactionList as [key, count]}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <span
              class="inline-flex"
              data-testid="note-reaction-wrap"
              onmouseenter={(e) => enterHover({ kind: "reaction", key }, e.currentTarget as HTMLElement)}
              onmouseleave={leaveHover}
            >
              <button
                type="button"
                class={inner.myReaction === key
                  ? "reaction mine inline-flex items-center gap-[3px] rounded-sm border border-primary px-[7px] py-px text-sm text-foreground disabled:cursor-default disabled:opacity-60"
                  : "reaction inline-flex items-center gap-[3px] rounded-sm border border-border px-[7px] py-px text-sm text-foreground disabled:cursor-default disabled:opacity-60"}
                disabled={!accountId || isRemoteCustomEmoji(key)}
                aria-label={isRemoteCustomEmoji(key) ? t("note_reaction_unavailable") : undefined}
                onclick={() => react(key)}
              >
                {#if key.startsWith(":")}
                  {@const e = reactionEmoji(key, emojiMap, instanceHost)}
                  <CustomEmoji name={e.name} url={e.url} showTitle={false} />
                {:else}
                  <UnicodeEmoji char={key} showTitle={false} />
                {/if}
                <span class="text-muted-foreground" data-testid={`note-reaction-count-${key}`}>{count}</span>
              </button>
            </span>
          {/each}
        </div>
      {/if}

      {#if effectiveShowActions && accountId}
        <footer class="actions mt-2 flex items-center gap-[14px] text-sm text-muted-foreground">
          <button type="button" class="inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground" aria-label={t("common_reply")} onclick={() => app.openCompose(accountId!, { replyTo: inner })}>
            <Reply size={16} /> {inner.replyCount || ""}
          </button>
          {#if canRenote}
            <button
              type="button"
              class={renoteBusy
                ? "inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground opacity-50"
                : "inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground"}
              aria-label="Renote"
              onclick={doRenote}
              onmouseenter={(e) => enterHover({ kind: "renote" }, e.currentTarget as HTMLElement)}
              onmouseleave={leaveHover}
            >
              <Repeat2 size={16} />
              {#if inner.renoteCount > 0}
                <span>{inner.renoteCount}</span>
              {/if}
            </button>
            <button type="button" class="inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground" aria-label={t("note_quote")} onclick={() => app.openCompose(accountId!, { quoteOf: inner })}>
              <Quote size={16} />
            </button>
          {/if}
          <div class="relative inline-flex h-6 items-center">
            <button
              type="button"
              bind:this={pickerBtn}
              class={showPicker
                ? "on inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground"
                : "inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground"}
              aria-label={t("note_reaction")}
              onclick={togglePicker}
            >
              <SmilePlus size={16} /> {inner.reactionCount || ""}
            </button>
            {#if showPicker && pickerPos}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (app.reactPicker = null)} onclick={() => (app.reactPicker = null)} role="presentation">
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  class="fixed"
                  style={`left:${pickerPos.left}px;top:${pickerPos.top}px;--picker-max-h:${pickerPos.maxHeight}px`}
                  onclick={(e) => e.stopPropagation()}
                  role="presentation"
                >
                  <ReactionPicker {accountId} onpick={react} />
                </div>
              </div>
            {/if}
          </div>
          <div class="relative inline-flex h-6 items-center">
            <button
              type="button"
              bind:this={noteMenuBtn}
              class={noteMenuOpen
                ? "on inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground"
                : "inline-flex h-6 items-center gap-1 rounded-md px-1 text-sm leading-none text-muted-foreground"}
              aria-label={t("note_more")}
              onclick={() => {
                app.reactPicker = null;
                noteMenuOpen = !noteMenuOpen;
              }}
            >
              <MoreHorizontal size={16} />
            </button>
            {#if noteMenuOpen && noteMenuPos}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="fixed inset-0 z-[1010]" use:portal onclick={() => (noteMenuOpen = false)} role="presentation">
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  class="fixed"
                  style={`left:${noteMenuPos.left}px;top:${clampMenuTop(noteMenuPos.top, noteMenuH, visibleBottom())}px`}
                  bind:clientHeight={noteMenuH}
                  onclick={(e) => e.stopPropagation()}
                  role="presentation"
                >
                  <NoteMenu {accountId} note={inner} pureRenoteOf={isPureRenote ? note : undefined} {tabId} listNoteId={tabId ? note.id : undefined} ontranslate={accountId ? startTranslate : undefined} onclose={() => (noteMenuOpen = false)} />
                </div>
              </div>
            {/if}
          </div>
        </footer>
      {/if}
    </div>
  </div>
  {#if hoverTarget && hoverPos && accountId}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <!-- position:fixedはそれ自身が新しいスタッキングコンテキストを作るため、z-indexは中の
         ReactionUsersPopover側ではなくこのラッパー自身に付けないと、Modal.svelte(z-[1000])
         などの祖先スタッキングコンテキストと正しく比較されず前面に出ない(Issue #301)。 -->
    <div
      use:portal
      class="z-[1010]"
      style="position: fixed; left: 0; top: 0;"
      onmouseenter={keepHover}
      onmouseleave={leaveHover}
    >
      <ReactionUsersPopover
        {accountId}
        noteId={inner.id}
        reactionKey={hoverTarget.kind === "reaction" ? hoverTarget.key : null}
        totalCount={hoverTarget.kind === "reaction" ? (inner.reactions[hoverTarget.key] ?? 0) : inner.renoteCount}
        left={hoverPos.left}
        top={hoverPos.top}
        {emojiMap}
        {instanceHost}
        onclose={closeHover}
      />
    </div>
  {/if}
</article>

<style>
  .selected {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .avatar {
    background: color-mix(in srgb, var(--surface-3) var(--column-opacity, 100%), transparent);
  }
  .cw-toggle {
    background: color-mix(in srgb, var(--surface-2) var(--column-opacity, 100%), transparent);
  }
  .note-text-collapsed {
    max-height: 150px;
  }
  .note-text-fade {
    background: linear-gradient(
      to bottom,
      transparent,
      color-mix(in srgb, var(--surface-1) var(--column-opacity, 100%), transparent)
    );
  }
  .poll-choice {
    background: color-mix(in srgb, var(--surface-2) var(--column-opacity, 100%), transparent);
  }
  .poll-choice:hover:not(:disabled) {
    background: color-mix(in srgb, var(--surface-3) var(--column-opacity, 100%), transparent);
  }
  .reaction {
    background: color-mix(in srgb, var(--surface-2) var(--column-opacity, 100%), transparent);
  }
  .reaction.mine {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .actions button:hover,
  .actions button.on {
    color: var(--accent);
    background: color-mix(in srgb, var(--surface-2) var(--column-opacity, 100%), transparent);
  }
</style>
