<script lang="ts">
  import { t } from "../lib/i18n";
  import type { MutePeriod, Note } from "../bindings/tauri.gen";
  import type { ProfileTarget } from "../lib/profileModal.svelte";
  import { app } from "../lib/store.svelte";
  import { acct, displayName } from "../lib/userDisplay";
  import { proxiedEmojiMap } from "../lib/emoji";
  import Modal from "./Modal.svelte";
  import Mfm from "../render/Mfm.svelte";
  import NoteCard from "./NoteCard.svelte";
  import FollowListModal from "./FollowListModal.svelte";
  import Avatar from "./Avatar.svelte";
  import UserMenu from "./UserMenu.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import ReportUserDialog from "./ReportUserDialog.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { portal } from "../lib/portal";
  import { actionsFor, pluginKeyItem, runPlugin, type PluginMenuItem } from "../lib/plugins.svelte";
  import { eventToChord, hasModifier, isTyping } from "../lib/keymap";
  import { clampMenuTop, visibleBottom } from "../lib/popoverPosition";
  import { MoreHorizontal } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { closeOnBack } from "../lib/closeOnBack";

  let { target, accountId, onclose }: { target: ProfileTarget; accountId: string; onclose: () => void } =
    $props();

  // NoteCard.svelte と同じパターン: リモートユーザーのカスタム絵文字はaccountの接続先
  // インスタンス経由のプロキシURLで解決する必要がある（生URLのままだと表示されないことがある）。
  const instanceHost = $derived(app.accounts.find((a) => a.id === accountId)?.host);

  type ProfileState =
    | { status: "loading" }
    | { status: "error"; message: string }
    | { status: "ready"; profile: Awaited<ReturnType<typeof app.getUserProfile>> };

  let profileState = $state<ProfileState>({ status: "loading" });
  let notes = $state<Note[]>([]);
  let notesBusy = $state(false);
  let notesDone = $state(false);
  let notesErr = $state<string | null>(null);
  let followBusy = $state(false);
  let followErr = $state<string | null>(null);
  let followListKind = $state<"followers" | "following" | null>(null);

  // 「…」メニュー(ミュート。Issue #545)。NoteCard のノートメニューと同じ portal + 固定配置。
  let userMenuOpen = $state(false);
  let userMenuAnchor = $state<HTMLElement | null>(null);
  let userMenuPos = $state<{ left: number; top: number } | null>(null);
  let actionBusy = $state(false);
  let actionErr = $state<string | null>(null);
  let confirmBlock = $state(false);
  let reportOpen = $state(false);
  let notice = $state<string | null>(null);
  const pluginItems = $derived(actionsFor("user"));

  function runUserPlugin(item: PluginMenuItem) {
    userMenuOpen = false;
    if (profileState.status !== "ready") return;
    void runPlugin(accountId, item, { type: "user", userId: profileState.profile.user.id });
  }

  // 割り当てたキーで、表示中のユーザーに対するプラグインの操作を動かす(Issue #559)。
  // プロフィールは aria-modal なので、App のキー処理は動かない。ここで window のキャプチャで受け、処理したキーは伝えない。
  $effect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || profileState.status !== "ready") return;
      // 確認・通報などのダイアログがプロフィールの上に開いている間は動かさない(aria-modal が自分の分より多い。Issue #570 と同じ考え方)。
      if (document.querySelectorAll('[aria-modal="true"]').length > 1) return;
      const chord = eventToChord(e);
      if (isTyping(document.activeElement) && !hasModifier(chord)) return; // 入力を奪わない
      const item = pluginKeyItem(chord, app.ui.keymap ?? {}, "user");
      if (!item) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return; // 押しっぱなしで繰り返さない
      runUserPlugin(item);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  const USER_MENU_W = 220;
  let userMenuH = $state(0);
  $effect(() => {
    if (!userMenuOpen || !userMenuAnchor) return;
    const r = userMenuAnchor.getBoundingClientRect();
    const left = Math.min(Math.max(8, r.right - USER_MENU_W), window.innerWidth - USER_MENU_W - 8);
    userMenuPos = { left, top: r.bottom + 6 };
  });

  // target が変わるたびに load() が再実行されるが、直前のユーザー向けに投げた
  // getUserProfile/getUserNotes が新しい load() 開始後に解決するレースがあり得る
  // (例: FollowListModal 経由で target が連続して切り替わる場合)。それが reset 後の
  // profileState/notes を汚染しないよう、呼び出しごとに世代番号を発行し、自分の世代が
  // 最新でなければ結果を無視する。
  let requestGen = 0;

  async function resolveUserId(): Promise<string> {
    if ("userId" in target) return target.userId;
    const acctStr = target.host ? `${target.username}@${target.host}` : target.username;
    const u = await app.resolveUserSilently(accountId, acctStr);
    return u.id;
  }

  async function load() {
    // target が変わって同じコンポーネントインスタンスが再利用されるケースがあるため、
    // 前のユーザーの状態を必ず捨てる。
    const myGen = ++requestGen;
    profileState = { status: "loading" };
    notes = [];
    notesDone = false;
    notesBusy = false;
    notesErr = null;
    followErr = null;
    followBusy = false; // 切り替え前の応答待ちは toggleFollow 側で世代を見て捨てるので、busy も引き継がない
    followListKind = null;
    actionErr = null;
    actionBusy = false;
    confirmBlock = false;
    reportOpen = false;
    notice = null;
    userMenuOpen = false;
    try {
      const userId = await resolveUserId();
      if (myGen !== requestGen) return;
      const profile = await app.getUserProfile(accountId, userId);
      if (myGen !== requestGen) return;
      profileState = { status: "ready", profile };
      void loadMoreNotes(profile.user.id, myGen);
    } catch (e) {
      if (myGen !== requestGen) return;
      profileState = { status: "error", message: String(e) };
    }
  }

  async function loadMoreNotes(userId: string, myGen: number = requestGen) {
    if (notesBusy || notesDone) return;
    notesBusy = true;
    notesErr = null;
    try {
      const untilId = notes.length > 0 ? notes[notes.length - 1].id : undefined;
      const page = await app.getUserNotes(accountId, userId, untilId);
      if (myGen !== requestGen) return; // 世代遅れの応答は profileState/notes に反映しない
      if (page.length === 0) notesDone = true;
      notes = [...notes, ...page];
    } catch (e) {
      if (myGen !== requestGen) return;
      notesErr = String(e);
    } finally {
      if (myGen === requestGen) notesBusy = false;
    }
  }

  async function toggleFollow() {
    if (profileState.status !== "ready" || profileState.profile.isFollowing === null) return;
    const gen = requestGen;
    const profile = profileState.profile;
    followBusy = true;
    followErr = null;
    const wasFollowing = profile.isFollowing;
    profile.isFollowing = !wasFollowing;
    try {
      if (wasFollowing) {
        await app.unfollowUser(accountId, profile.user.id);
      } else {
        await app.followUser(accountId, profile.user.id);
      }
    } catch (e) {
      if (gen !== requestGen) return; // 切り替え後は、別ユーザーの表示を巻き戻さない
      profile.isFollowing = wasFollowing;
      followErr = String(e);
    } finally {
      if (gen === requestGen) followBusy = false;
    }
  }

  type ReadyProfile = Extract<ProfileState, { status: "ready" }>["profile"];

  // ミュート/ブロック/リノートミュートの共通の流れ。busy 制御、世代番号による古い応答の無視、
  // 「すでにその状態だった」エラーのときの表示補正をまとめる。`stale` は、そのエラーコードが
  // 含まれていたときに、表示を直して補正メッセージを出す。
  async function runUserAction(
    op: (userId: string) => Promise<unknown>,
    onDone: (profile: ReadyProfile) => void,
    stale?: { code: string; message: string; fix: (profile: ReadyProfile) => void },
  ) {
    if (profileState.status !== "ready" || actionBusy) return;
    const gen = requestGen;
    const userId = profileState.profile.user.id;
    userMenuOpen = false;
    actionBusy = true;
    actionErr = null;
    notice = null;
    try {
      await op(userId);
      if (gen === requestGen && profileState.status === "ready") onDone(profileState.profile);
    } catch (e) {
      if (gen === requestGen) {
        if (stale && String(e).includes(stale.code) && profileState.status === "ready") {
          stale.fix(profileState.profile);
          actionErr = stale.message;
        } else {
          actionErr = String(e);
        }
      }
    } finally {
      if (gen === requestGen) actionBusy = false; // 切り替え後の新しいプロフィールの busy を、古い呼び出しが触らない
    }
  }

  const mute = (period: MutePeriod) =>
    runUserAction(
      (userId) => app.muteUser(accountId, userId, period),
      (p) => (p.isMuted = true),
      {
        code: "ALREADY_MUTING",
        message: t("profile_already_muted"),
        fix: (p) => (p.isMuted = true),
      },
    );

  const unmute = () =>
    runUserAction(
      (userId) => app.unmuteUser(accountId, userId),
      (p) => (p.isMuted = false),
      {
        code: "NOT_MUTING",
        message: t("profile_already_unmuted"),
        fix: (p) => (p.isMuted = false),
      },
    );

  const renoteMute = () =>
    runUserAction(
      (userId) => app.renoteMuteUser(accountId, userId),
      (p) => (p.isRenoteMuted = true),
      {
        code: "ALREADY_MUTING",
        message: t("profile_already_renote_muted"),
        fix: (p) => (p.isRenoteMuted = true),
      },
    );

  const unrenoteMute = () =>
    runUserAction(
      (userId) => app.unrenoteMuteUser(accountId, userId),
      (p) => (p.isRenoteMuted = false),
      {
        code: "NOT_MUTING",
        message: t("profile_already_renote_unmuted"),
        fix: (p) => (p.isRenoteMuted = false),
      },
    );

  // ブロックの確認後に呼ぶ。サーバーはブロック時にフォローを外すので、表示も外す。
  const block = () => {
    confirmBlock = false;
    return runUserAction(
      (userId) => app.blockUser(accountId, userId),
      (p) => {
        p.isBlocking = true;
        if (p.isFollowing !== null) p.isFollowing = false;
      },
      {
        code: "ALREADY_BLOCKING",
        message: t("profile_already_blocked"),
        fix: (p) => (p.isBlocking = true),
      },
    );
  };

  const unblock = () =>
    runUserAction(
      (userId) => app.unblockUser(accountId, userId),
      (p) => (p.isBlocking = false),
      {
        code: "NOT_BLOCKING",
        message: t("profile_already_unblocked"),
        fix: (p) => (p.isBlocking = false),
      },
    );

  // 「リストに追加」パネルへ渡す(状態とエラー表示はパネルが持つ)。
  const loadLists = () => {
    if (profileState.status !== "ready") return Promise.resolve([]);
    return app.listUserListsWithMembership(accountId, profileState.profile.user.id);
  };
  const toggleList = (listId: string, add: boolean) => {
    if (profileState.status !== "ready") return Promise.resolve();
    const userId = profileState.profile.user.id;
    return add ? app.addUserToList(accountId, listId, userId) : app.removeUserFromList(accountId, listId, userId);
  };

  // 通報ダイアログの送信。成功したら閉じて、プロフィール上に通知を出す。失敗は throw してダイアログに出す。
  async function submitReport(comment: string) {
    if (profileState.status !== "ready") return;
    const gen = requestGen;
    await app.reportUser(accountId, profileState.profile.user.id, comment);
    if (gen !== requestGen) return; // 送信中にプロフィールが切り替わったら、新しい側を触らない
    reportOpen = false;
    notice = t("profile_reported");
  }

  function openProfilePage() {
    if (profileState.status !== "ready" || !profileState.profile.profileUrl) return;
    userMenuOpen = false;
    void openUrl(profileState.profile.profileUrl);
  }

  // メニューを開いているときの Escape は、メニューだけ閉じる(モーダルまで閉じない)。メニューは portal で
  // モーダルの外にあるので、フォーカスがどちらにあっても効くよう window の捕捉で受ける。
  function onWindowKeydown(e: KeyboardEvent) {
    if (e.key !== "Escape" || !userMenuOpen) return;
    userMenuOpen = false;
    e.stopPropagation();
  }

  function addAsColumn() {
    if (profileState.status !== "ready") return;
    void app.addColumn(
      accountId,
      { type: "user", userId: profileState.profile.user.id },
      { kind: "keywords", value: [] },
      undefined,
      displayName(profileState.profile.user),
    );
    onclose();
  }

  $effect(() => {
    void load();
  });

  // Column.svelte のタイムライン無限スクロールと同じ閾値(残り300px)で追加取得する。
  // notesErr が立っている間はスクロールのたびに再試行してしまう(失敗した直後は既に閾値内に
  // いるため)のを防ぐため、エラー時は無視する。再試行は下の再試行ボタン経由のみとする。
  const mobileUi = $derived(app.useMobileUi());

  function onNotesScroll(e: Event) {
    if (profileState.status !== "ready" || notesErr) return;
    const el = e.currentTarget as HTMLElement;
    if (el.scrollTop + el.clientHeight >= el.scrollHeight - 300) {
      void loadMoreNotes(profileState.profile.user.id);
    }
  }
</script>

<svelte:window onkeydowncapture={onWindowKeydown} />

<Modal title={t("profile_title")} {onclose} maxHeight={mobileUi ? "100%" : undefined}>
  <!-- モバイルは全画面ページ。プロフィール全体を1つのスクロール領域にし(ノート一覧の自前スクロールは
       やめる)、無限スクロールもこの領域のscrollで行う(Issue #450)。PCでは素通し(display: contents)で
       従来どおりノート一覧が自前スクロールする。同じ要素のままクラスだけ切り替えるのは、{#if}で
       分岐すると切替時に中身が作り直されるため。 -->
  <div
    class={mobileUi ? "-mx-4 min-h-0 flex-1 overflow-y-auto px-4" : "contents"}
    data-testid="profile-scroll"
    onscroll={mobileUi ? onNotesScroll : undefined}
  >
    {#if profileState.status === "loading"}
      <p class="text-sm text-muted-foreground">{t("common_loading")}</p>
    {:else if profileState.status === "error"}
      <p class="my-2 text-sm text-destructive">{profileState.message}</p>
      <Button variant="outline" size="sm" onclick={load}>{t("common_retry")}</Button>
    {:else}
      {@const profile = profileState.profile}
      {#if profile.user.bannerUrl}
        <img class="block aspect-[3/1] w-[calc(100%+32px)] -mx-4 rounded-md object-cover" src={profile.user.bannerUrl} alt="" />
      {/if}
      <div class={profile.user.bannerUrl ? "flex items-end gap-2.5 -mt-[22px] pl-1" : "mt-2 flex items-end gap-2.5"}>
        <Avatar
          isCat={profile.user.isCat}
          avatarBlurhash={profile.user.avatarBlurhash}
          class="h-14 w-14 flex-none"
        >
          {#if profile.user.avatarUrl}
            <img class="h-full w-full rounded-[var(--avatar-radius,20%)] border-2 border-background object-cover" src={profile.user.avatarUrl} alt="" />
          {:else}
            <div class="avatar-ph h-full w-full rounded-[var(--avatar-radius,20%)] border-2 border-background"></div>
          {/if}
        </Avatar>
        <div class="flex min-w-0 flex-1 flex-col gap-px">
          <span class="text-sm font-semibold"
            ><Mfm text={displayName(profile.user)} emojis={proxiedEmojiMap(profile.user.emojis, instanceHost)} simple
            /></span
          >
          <span class="text-sm text-muted-foreground">{acct(profile.user)}</span>
          {#if profile.isMuted}
            <span class="inline-flex w-fit items-center rounded-sm border border-border px-1 text-xs text-muted-foreground">{t("profile_muted")}</span>
          {/if}
          {#if profile.isBlocking}
            <span class="inline-flex w-fit items-center rounded-sm border border-border px-1 text-xs text-muted-foreground">{t("profile_blocked")}</span>
          {/if}
        </div>
        {#if !profile.isSelf}
          <Button
            size="sm"
            variant={profile.isFollowing ? "outline" : "default"}
            class="flex-none rounded-full {profile.isFollowing ? 'hover:border-destructive hover:text-destructive' : ''}"
            disabled={followBusy || profile.isBlocking === true}
            title={profile.isBlocking === true ? t("profile_follow_blocked") : undefined}
            onclick={toggleFollow}
          >
            {profile.isFollowing ? t("profile_unfollow") : t("profile_follow")}
          </Button>
          <span class="flex-none" bind:this={userMenuAnchor}>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={t("profile_user_menu")}
              disabled={actionBusy}
              onclick={() => (userMenuOpen = !userMenuOpen)}
            >
              <MoreHorizontal size={16} />
            </Button>
          </span>
          {#if userMenuOpen && userMenuPos}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="fixed inset-0 z-[1010]" use:portal use:closeOnBack={() => (userMenuOpen = false)} onclick={() => (userMenuOpen = false)} role="presentation">
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="fixed"
                style={`left:${userMenuPos.left}px;top:${clampMenuTop(userMenuPos.top, userMenuH, visibleBottom())}px`}
                bind:clientHeight={userMenuH}
                onclick={(e) => e.stopPropagation()}
                role="presentation"
              >
                <UserMenu
                  {pluginItems}
                  onplugin={runUserPlugin}
                  muted={profile.isMuted}
                  onmute={mute}
                  onunmute={unmute}
                  renoteMuted={profile.isRenoteMuted}
                  onrenotemute={renoteMute}
                  onunrenotemute={unrenoteMute}
                  blocking={profile.isBlocking}
                  onblock={() => {
                    userMenuOpen = false;
                    confirmBlock = true;
                  }}
                  onunblock={unblock}
                  loadLists={loadLists}
                  togglelist={toggleList}
                  profileUrl={profile.profileUrl}
                  onopen={openProfilePage}
                  onreport={() => {
                    userMenuOpen = false;
                    reportOpen = true;
                  }}
                />
              </div>
            </div>
          {/if}
        {/if}
      </div>
      {#if followErr}<p class="my-2 text-sm text-destructive">{followErr}</p>{/if}
      {#if actionErr}<p class="my-2 text-sm text-destructive">{actionErr}</p>{/if}
      {#if notice}<p class="my-2 text-sm text-muted-foreground">{notice}</p>{/if}
      {#if profile.user.bio}
        <p class="mt-2.5 mb-0 whitespace-pre-wrap break-words text-sm leading-normal"
          ><Mfm text={profile.user.bio} emojis={proxiedEmojiMap(profile.user.emojis, instanceHost)} /></p
        >
      {/if}
      <div class="mt-2.5 flex gap-1">
        <!-- aria-label で明示: "フォロー中" の文字列を含む accessible name にすると
             フォロー/フォロー解除トグルボタンを name=/フォロー/ で探すクエリと衝突するため -->
        <Button variant="ghost" size="xs" aria-label="following-count" onclick={() => (followListKind = "following")}>
          <strong class="font-semibold text-foreground">{profile.user.followingCount}</strong> {t("profile_following")}
        </Button>
        <Button variant="ghost" size="xs" aria-label="followers-count" onclick={() => (followListKind = "followers")}>
          <strong class="font-semibold text-foreground">{profile.user.followersCount}</strong> {t("profile_followers")}
        </Button>
        <span class="px-1.5 py-[3px] text-sm text-muted-foreground"
          ><strong class="font-semibold text-foreground">{profile.user.notesCount}</strong> {t("profile_notes")}</span
        >
      </div>
      <Button variant="outline" size="sm" class="mt-2.5" onclick={addAsColumn}>{t("profile_add_column")}</Button>
      <div
        class={mobileUi
        ? "mt-3 flex flex-col gap-2 border-t border-border pt-2.5"
        : "mt-3 flex max-h-[40vh] flex-col gap-2 overflow-y-auto border-t border-border pt-2.5"}
        data-testid="profile-notes-scroll"
        onscroll={onNotesScroll}
      >
        {#each notes as note (note.id)}
          <NoteCard {note} {accountId} />
        {/each}
        {#if notesBusy}<p class="m-0 text-center text-sm text-muted-foreground">{t("common_loading")}</p>{/if}
        {#if notesErr}
          <p class="my-2 text-sm text-destructive">{notesErr}</p>
          <Button variant="outline" size="sm" onclick={() => loadMoreNotes(profile.user.id)} disabled={notesBusy}>{t("common_retry")}</Button>
        {/if}
      </div>
      {#if followListKind}
        <FollowListModal
          kind={followListKind}
          userId={profile.user.id}
          {accountId}
          onclose={() => (followListKind = null)}
        />
      {/if}
      {#if confirmBlock}
        <ConfirmDialog
          title={t("profile_block")}
          message={t("profile_block_confirm", { acct: acct(profile.user) })}
          confirmLabel={t("profile_block_action")}
          danger
          z={1020}
          onConfirm={block}
          onCancel={() => (confirmBlock = false)}
        />
      {/if}
      {#if reportOpen}
        <ReportUserDialog acct={acct(profile.user)} onsubmit={submitReport} oncancel={() => (reportOpen = false)} />
      {/if}
    {/if}
  </div>
</Modal>

<style>
  .avatar-ph {
    background: color-mix(in srgb, var(--surface-3) var(--column-opacity, 100%), transparent);
  }
</style>
