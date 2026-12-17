<script lang="ts">
  import { t } from "./lib/i18n";
  import { onMount } from "svelte";
  import { app } from "./lib/store.svelte";
  import type { TabView } from "./lib/store.svelte";
  import type { Account } from "./bindings/tauri.gen";
  import Pane from "./ui/Pane.svelte";
  import AddAccount from "./ui/AddAccount.svelte";
  import ReauthBanner from "./ui/ReauthBanner.svelte";
  import AddColumnModal from "./ui/AddColumnModal.svelte";
  import SearchModal from "./ui/SearchModal.svelte";
  import ColumnSettings from "./ui/ColumnSettings.svelte";
  import ComposeBar from "./ui/ComposeBar.svelte";
  import Settings from "./ui/Settings.svelte";
  import Backstage from "./ui/Backstage.svelte";
  import AppMenu from "./ui/AppMenu.svelte";
  import ProfileModal from "./ui/ProfileModal.svelte";
  import Modal from "./ui/Modal.svelte";
  import { currentProfileTarget, currentProfileAccountId, closeProfile } from "./lib/profileModal.svelte";
  import { buildKeymap, eventToChord, hasModifier, isPluginAction, isTyping } from "./lib/keymap";
  import { Pencil } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { setupPendingShareListener } from "./lib/pendingShare";
  import { pageOrder } from "./lib/swipeNav";
  import PluginNotice from "./ui/PluginNotice.svelte";
  import { livePluginActions, loadPlugins } from "./lib/plugins.svelte";

  // ユーザのキー上書きを反映した実効キーマップ（設定変更で即反映）。プラグインの操作は、今動かせるものだけ含める。
  const keymap = $derived(buildKeymap(app.ui.keymap ?? {}, livePluginActions()));
  // モバイル版UIかPC版UIか(設定→表示で上書き可能、既定はOS判定。Issue #51)
  const useMobileUi = $derived(app.useMobileUi());
  // PC版で投稿欄をカラム領域の下に置くか(設定→レイアウトの「投稿欄の位置」。Issue #548)。
  // モバイル版は投稿欄自体を出さないため常にfalse。
  const composeAtBottom = $derived(!useMobileUi && app.ui.composePosition === "bottom");
  // 画面最上端のステータスバー分のセーフエリアを、headerではなく下の要素(バナー/main)が確保するか。
  // スマホUIではheaderが無く、PC版でも投稿欄が下にあるとheaderが最上端に来ない。
  const contentOwnsTopInset = $derived(useMobileUi || composeAtBottom);

  // モバイル版: カラム間の横スワイプをCSS Scroll Snapで実現する(Issue #296)。
  // 実際にスクロールするDOM要素は、カラムが2つ以上ある場合はPane.svelteのrow描画内側div
  // (トップレベルのPane呼び出し=root、node={app.paneRoot}のときのみ)であり、
  // App.svelte側のこの外側div([data-columns-scroll])ではない
  // (flex-auto子1個をラップするだけでscrollWidth===clientWidthとなり実際には
  // スクロールしないため; カラムが1つだけのLeafケースは、そもそもスワイプ対象が
  // 無いため考慮不要)。そのためScroll Snap自体の付与・着地検知はPane.svelte側で行い、
  // ここではPane.svelteが`onRowScrollElement`経由で渡してくる実DOM要素への参照だけを
  // 保持し、フォーカス変更時の再センタリングに使う。
  let columnsScrollEl = $state<HTMLElement | null>(null);

  // フォーカス対象カラムが変わるたび(スワイプ着地・タブバータップ以外にキーボード
  // ショートカット等の経路もある)、モバイルでは外側スクロール位置をアニメーション
  // 無しで追随させる。Pane.svelte側のonRowSettledがapp.focusColumnを呼んだ結果として
  // この$effectが再度走っても、既に正しい位置にいるためscrollLeftの代入は無変化(冪等)。
  $effect(() => {
    const groupId = app.focusedGroupId;
    if (!useMobileUi || !columnsScrollEl || !groupId) return;
    const order = pageOrder(app.paneRoot);
    const idx = order.indexOf(groupId);
    if (idx < 0) return;
    const width = columnsScrollEl.clientWidth;
    if (width <= 0) return;
    columnsScrollEl.scrollLeft = idx * width;
  });

  let showAdd = $state(false);
  let showAddColumn = $state(false);
  let showSearch = $state(false);
  let editTab = $state<TabView | null>(null);
  type SettingsSection = "accounts" | "layout" | "notify" | "mute" | "keys";
  let showSettings = $state(false);
  let settingsInitial = $state<SettingsSection>("notify");
  let addTabGroupId = $state<string | null>(null);
  let columnSettingsGroupId = $state<string | null>(null);
  let reauthAccount = $state<Account | null>(null);
  // 再認証が必要なアカウントの案内。アカウント追加/再認証の画面では出さない(その画面が案内そのもの)。
  const showReauthBanner = $derived(
    !app.booting && app.accounts.length > 0 && app.needsLogin.size > 0 && !showAdd && !reauthAccount,
  );

  function openSettings(section: SettingsSection) {
    settingsInitial = section;
    showSettings = true;
  }
  function addAccountFromSettings() {
    showSettings = false;
    showAdd = true;
  }
  function startReauth(account: Account) {
    showSettings = false;
    reauthAccount = account;
  }

  function openAddColumn() {
    addTabGroupId = null; // 新しい視覚カラム
    editTab = null;
    showAddColumn = true;
  }
  function openAddTab(groupId: string) {
    addTabGroupId = groupId; // 既存カラムにタブ追加
    editTab = null;
    showAddColumn = true;
  }
  function openEditTab(tab: TabView) {
    editTab = tab; // 既存タブを編集
    addTabGroupId = null;
    showAddColumn = true;
  }
  function openColumnSettings(groupId: string) {
    columnSettingsGroupId = groupId; // カラム(視覚カラム)自体の設定
  }

  let pendingSplitGroupId = $state<string | null>(null);

  async function splitDown(groupId: string) {
    const newGroupId = await app.splitPane(groupId, "column");
    if (!newGroupId) return;
    pendingSplitGroupId = newGroupId;
    openAddTab(newGroupId);
  }

  async function splitRight(groupId: string) {
    const newGroupId = await app.splitPane(groupId, "row");
    if (!newGroupId) return;
    pendingSplitGroupId = newGroupId;
    openAddTab(newGroupId);
  }

  function onGlobalKey(e: KeyboardEvent) {
    // 投稿欄などが先に処理したキーは、ここでは動かさない(二重実行しない)。
    if (e.defaultPrevented) return;
    const chord = eventToChord(e);
    // 入力中はキーバインドを無効化（タイプを妨げない）。ただし、修飾キー付きのプラグインの操作だけは通す(Issue #559)。
    const typing = isTyping(document.activeElement);
    if (typing && (!hasModifier(chord) || e.key === "Escape")) return;
    // Esc: 開いているリアクションピッカー/投稿モーダルを閉じる
    if (e.key === "Escape") {
      if (app.reactPicker) {
        app.reactPicker = null;
        e.preventDefault();
      } else if (app.showComposeModal) {
        app.showComposeModal = false;
        e.preventDefault();
      }
      return;
    }
    // モーダル表示中はキーバインド無効（各モーダルの Esc 等に委ねる）。個々の showXxx フラグを
    // 列挙すると、ProfileModal や ConfirmDialog など列挙漏れのモーダルでショートカットが漏れる
    // (Issue #570)。aria-modal の要素が DOM にあるかで一括判定する。
    if (document.querySelector('[aria-modal="true"]')) return;
    if (showAdd || showAddColumn || showSearch || showSettings || app.showComposeModal || app.errorModal) return;
    const action = keymap.get(chord);
    if (!action) return;
    // 入力中に動かせるのは、プラグインの操作だけ。組み込みの操作は、これまでどおり動かさない。
    if (typing && !isPluginAction(action)) return;
    e.preventDefault();
    // プラグインの操作は、押しっぱなしで繰り返さない(書き込みのある操作が何度も動かないように)。組み込みの操作は繰り返す。
    if (e.repeat && isPluginAction(action)) return;
    app.runKeyAction(action);
  }

  onMount(() => {
    void app.boot();
    void loadPlugins();
    window.addEventListener("keydown", onGlobalKey);
    const stopPendingShareListener = setupPendingShareListener();
    return () => {
      window.removeEventListener("keydown", onGlobalKey);
      stopPendingShareListener();
    };
  });
</script>

{#snippet composeHeader()}
  <!-- 投稿バー。上置きのときはステータスバー分のセーフエリアを自身が確保する。
       下置きのときは直下のAppMenuが下端のセーフエリアを確保するため、上下とも6pxでよい。 -->
  <header
    class={composeAtBottom
      ? "flex flex-none items-start gap-2.5 border-t border-border bg-muted p-[6px_max(10px,var(--safe-right))_6px_max(10px,var(--safe-left))]"
      : "flex flex-none items-start gap-2.5 border-b border-border bg-muted p-[max(6px,var(--safe-top))_max(10px,var(--safe-right))_6px_max(10px,var(--safe-left))]"}
  >
    {#if app.accounts.length > 0}
      <ComposeBar />
    {:else}
      <div class="flex-1"></div>
    {/if}
  </header>
{/snippet}

<div class="flex h-screen flex-col overflow-hidden">
  <!-- 上部: 投稿バー(スマホでは非表示、設定で下置きも可)。「＋カラム」「設定」は下部バー左端のAppMenuへ移設(Issue #96)。
       スマホUIでは投稿欄自体を表示しないため、headerはPC版でのみ表示する。 -->
  {#if !useMobileUi && !composeAtBottom}
    {@render composeHeader()}
  {/if}

  <!-- 再認証の案内(Issue #553)。最上端のセーフエリアをheaderが確保しない場合(スマホUI/投稿欄が下)は、
       バナーが出ている間はバナー自身がステータスバー分を確保し、下の main は確保しない(二重に空かないようにする)。 -->
  {#if showReauthBanner}
    <div class="flex-none" class:pt-[var(--safe-top)]={contentOwnsTopInset}>
      <ReauthBanner onOpenAccounts={() => openSettings("accounts")} />
    </div>
  {/if}

  <!-- スマホUIではheaderが無いため、main自身がステータスバー分のセーフエリアを確保しないと
       カラムのタブバーがステータスバーに被る(Issue #257)。PC版でも投稿欄が下(Issue #548)なら同様。
       上置きのPC版はheaderが既に確保している。ただし、上のバナーが出ている間は、バナーが確保する。 -->
  <main class="min-h-0 min-w-0 flex-1" class:pt-[var(--safe-top)]={contentOwnsTopInset && !showReauthBanner}>
    {#if app.booting}
      <div class="grid h-full place-items-center p-6 text-center text-muted-foreground">{t("common_starting")}</div>
    {:else if showAdd || reauthAccount || app.accounts.length === 0}
      <AddAccount
        reauthAccount={reauthAccount ?? undefined}
        onclose={
          app.accounts.length > 0
            ? () => {
                showAdd = false;
                reauthAccount = null;
              }
            : undefined
        }
      />
    {:else if app.groups.length === 0}
      <div class="grid h-full place-items-center p-6 text-center text-muted-foreground">
        {t("column_empty_hint")}
      </div>
    {:else}
      <!-- data-columns-scrollはE2E/デバッグ向けのマーカー属性として残すが、Scroll Snap
           CSS/ハンドラ自体は(カラムが2つ以上あるときは実際にスクロールしない要素のため)
           ここには付けない。実スクロール要素の参照はPane.svelteのonRowScrollElement経由で
           columnsScrollElへ受け取る(Leafケース=カラム1つのみのときはbind先が無いため
           columnsScrollElはnullのままだが、その場合はスワイプ対象自体が無いため問題ない)。 -->
      <div class="flex h-full overflow-x-auto" data-columns-scroll>
        <Pane
          node={app.paneRoot}
          root={true}
          onRowScrollElement={(el) => (columnsScrollEl = el)}
          onAddTab={openAddTab}
          onEditTab={openEditTab}
          onEditGroup={openColumnSettings}
          onSplitDown={splitDown}
          onSplitRight={splitRight}
        />
      </div>
    {/if}
  </main>

  {#if composeAtBottom}
    {@render composeHeader()}
  {/if}

  {#if app.accounts.length > 0 && !app.booting}
    <!-- AppMenu(＋カラム/設定)はBackstageバー左端に並べるが、Backstage.svelte自体はログ専用の
         責務を保つため変更しない。Backstageは幅いっぱいに描画されるよう flex-1 の枠で包む。 -->
    <div class="flex flex-none">
      <AppMenu
        onAddColumn={openAddColumn}
        onOpenSearch={() => (showSearch = true)}
        onOpenSettings={() => openSettings("accounts")}
      />
      <div class="min-w-0 flex-1">
        <Backstage
          onReauth={(accountId) => {
            const acc = app.accounts.find((a) => a.id === accountId);
            if (acc) startReauth(acc);
          }}
        />
      </div>
    </div>
  {/if}

  {#if useMobileUi && app.accounts.length > 0 && !app.booting}
    <button
      class={[
        "fixed right-[calc(20px+var(--safe-right))] z-40 grid size-14 place-items-center rounded-full bg-primary text-white shadow-[0_3px_10px_rgba(0,0,0,0.3)]",
        // タブバーが下だと右端のメニューボタンに重なるため、タブバーの高さ分だけ持ち上げる(Issue #577)。
        app.ui.tabBarPosition === "bottom" ? "bottom-[calc(60px+var(--safe-bottom))]" : "bottom-[calc(20px+var(--safe-bottom))]",
      ]}
      onclick={() => app.openCompose(app.defaultAccountId())}
      title={t("common_post")}
    >
      <Pencil size={20} />
    </button>
  {/if}

  {#if app.showComposeModal}
    <Modal title={t("common_post")} onclose={() => (app.showComposeModal = false)} maxHeight="100%">
      <ComposeBar onPosted={() => (app.showComposeModal = false)} expanded />
    </Modal>
  {/if}

  {#if showAddColumn}
    <AddColumnModal
      groupId={addTabGroupId}
      editTab={editTab ?? undefined}
      onclose={() => {
        showAddColumn = false;
        if (pendingSplitGroupId) {
          void app.discardEmptyGroup(pendingSplitGroupId);
          pendingSplitGroupId = null;
        }
      }}
    />
  {/if}
  {#if showSearch}
    <SearchModal onclose={() => (showSearch = false)} />
  {/if}
  {#if columnSettingsGroupId}
    <ColumnSettings groupId={columnSettingsGroupId} onclose={() => (columnSettingsGroupId = null)} />
  {/if}
  {#if showSettings}
    <Settings
      initial={settingsInitial}
      onAddAccount={addAccountFromSettings}
      onReauth={startReauth}
      onclose={() => (showSettings = false)}
    />
  {/if}
  {#if currentProfileTarget()}
    <ProfileModal
      target={currentProfileTarget()!}
      accountId={currentProfileAccountId() ?? app.defaultAccountId()}
      onclose={closeProfile}
    />
  {/if}
  {#if app.errorModal}
    <Modal title={t("common_error")} compact onclose={() => (app.errorModal = null)}>
      <p class="mb-3.5 mt-0 whitespace-pre-wrap break-words text-sm text-foreground">{app.errorModal}</p>
      <div class="flex justify-end">
        <Button onclick={() => (app.errorModal = null)}>{t("common_got_it")}</Button>
      </div>
    </Modal>
  {/if}

  <PluginNotice />
</div>
