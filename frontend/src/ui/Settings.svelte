<script lang="ts">
  import { t } from "../lib/i18n";
  import type { Account } from "../bindings/tauri.gen";
  import NotifySection from "./settings/NotifySection.svelte";
  import SpeechSection from "./settings/SpeechSection.svelte";
  import MuteSection from "./settings/MuteSection.svelte";
  import LayoutSection from "./settings/LayoutSection.svelte";
  import MobileSection from "./settings/MobileSection.svelte";
  import AppearanceSection from "./settings/AppearanceSection.svelte";
  import BackgroundSection from "./settings/BackgroundSection.svelte";
  import ReactionSection from "./settings/ReactionSection.svelte";
  import ExternalIntegrationSection from "./settings/ExternalIntegrationSection.svelte";
  import McpSection from "./settings/McpSection.svelte";
  import PluginSection from "./settings/PluginSection.svelte";
  import DataSection from "./settings/DataSection.svelte";
  import CacheBackendSettings from "./settings/CacheBackendSettings.svelte";
  import DeveloperSection from "./settings/DeveloperSection.svelte";
  import AccountsSection from "./settings/AccountsSection.svelte";
  import KeysSection from "./settings/KeysSection.svelte";
  import AboutSection from "./settings/AboutSection.svelte";
  import Modal from "./Modal.svelte";
  import { isIosPlatform, isMobilePlatform } from "../lib/platform";
  import { app } from "../lib/store.svelte";
  import { onDestroy, tick } from "svelte";
  import { SECTION_LABELS, type SectionId } from "./settings/sections";
  import SettingsSearchBox from "./settings/SettingsSearchBox.svelte";
  import SettingsSearchResults from "./settings/SettingsSearchResults.svelte";
  import { SETTINGS_SEARCH_INDEX, type SearchEntry } from "./settings/searchIndex";
  import { searchSettings } from "./settings/search";
  import { cancelHighlight, jumpToField } from "./settings/jumpToField";

  let {
    onclose,
    onAddAccount,
    onReauth,
    initial = "notify",
  }: {
    onclose: () => void;
    onAddAccount: () => void;
    onReauth: (account: Account) => void;
    initial?: SectionId;
  } = $props();

  // モバイル(振動等)はデスクトップでは意味を持たないタブ自体を隠す。
  // 開発者オプションは「Tsumugiについて」タブのバージョン表示を7回タップして解除するまで隠す
  // (Issue #326)。app.ui.developerOptionsEnabled は設定モーダルを開いたまま解除されうるため
  // $derived で再計算させる(constでは解除後もタブが出ない)。
  const nav = $derived(
    (
      [
        "accounts",
        "layout",
        ...(isMobilePlatform ? (["mobile"] as const) : []),
        "appearance",
        "background",
        "reaction",
        "externalIntegration",
        ...(isMobilePlatform ? [] : (["mcp"] as const)),
        "plugins",
        "data",
        "notify",
        "speech",
        "mute",
        "keys",
        "about",
        ...(app.ui.developerOptionsEnabled ? (["developer"] as const) : []),
      ] satisfies SectionId[]
    ).map((id) => ({ id, label: SECTION_LABELS[id]() })),
  );

  // initial は開いた時点の初期タブのみ。モーダルは開くたび再生成されるので初期値参照でよい。
  // svelte-ignore state_referenced_locally
  let active = $state<SectionId>(initial);

  // 設定の検索(Issue #211)。デスクトップに出ないタブ(モバイル専用・MCP・未解除の開発者オプション)と、
  // モバイルに無い項目(desktopOnly)と iOS に無い項目(notIos)は結果に出さない: 選んでも移動先が無いため。
  let query = $state("");
  let activeIndex = $state(0);
  const searching = $derived(query.trim() !== "");
  const visibleSections = $derived(new Set<SectionId>(nav.map((n) => n.id)));
  const results = $derived(
    searchSettings(
      SETTINGS_SEARCH_INDEX,
      query,
      (e) => visibleSections.has(e.section) && !(e.desktopOnly && isMobilePlatform) && !(e.notIos && isIosPlatform),
    ),
  );

  async function selectResult(entry: SearchEntry) {
    active = entry.section;
    query = "";
    await tick();
    await jumpToField(entry.anchorId);
  }

  onDestroy(cancelHighlight);

  // モバイルUIでは左タブ+右ペインをやめ、上部の横スクロールタブ帯+1カラム本文にする(Issue #450)。
  const mobileUi = $derived(app.useMobileUi());

  // 選択中のタブがタブ帯の外にあれば見える位置までスクロールする
  let stripEl = $state<HTMLElement | null>(null);
  $effect(() => {
    void active;
    stripEl?.querySelector('[aria-selected="true"]')?.scrollIntoView({ inline: "center", block: "nearest" });
  });
</script>

{#snippet sections()}
  {#if active === "accounts"}
    <AccountsSection {onAddAccount} {onReauth} />
  {:else if active === "layout"}
    <LayoutSection />
  {:else if active === "mobile"}
    <MobileSection />
  {:else if active === "appearance"}
    <AppearanceSection />
  {:else if active === "background"}
    <BackgroundSection />
  {:else if active === "reaction"}
    <ReactionSection />
  {:else if active === "externalIntegration"}
    <ExternalIntegrationSection />
  {:else if active === "mcp"}
    <McpSection />
  {:else if active === "plugins"}
    <PluginSection />
  {:else if active === "data"}
    <!-- 保存バー(sticky)の効く範囲を DataSection の中に限る。包まないと、下の
         CacheBackendSettings までスクロールしても DataSection の保存バーが被さる。 -->
    <div><DataSection /></div>
    <hr class="my-5 border-0 border-t border-border" />
    <CacheBackendSettings />
  {:else if active === "notify"}
    <NotifySection />
  {:else if active === "speech"}
    <SpeechSection />
  {:else if active === "mute"}
    <MuteSection />
  {:else if active === "keys"}
    <KeysSection />
  {:else if active === "about"}
    <AboutSection />
  {:else if active === "developer"}
    <DeveloperSection />
  {/if}
{/snippet}

<Modal title={t("common_settings")} {onclose} width="640px" maxHeight={mobileUi ? undefined : "83vh"}>
  <!-- PC/モバイルで要素を同じ位置・同じ種類のままクラスだけ切り替える。{#if}で分岐すると
       UIモード切替(レイアウトの保存直後)で本文セクションが作り直され、「保存しました」等の表示が消える。
       PC: rounded-b-[11px]はModal.svelteのrounded-xl(12px) - border(1px)を差し引いた値
       （このdivはModalの内側にネガティブマージンで縁までにじみ出すため、外側の角丸に沿わせる必要がある）。
       スタイルガイド(docs/design/style-guide.md §2)が認める「親要素のborder-width分を差し引く」例外。
       PC: 高さ上限はModalのmaxHeight(83vh、枠のborder/p-4/ヘッダー込み)に任せ、このdivは残りを埋める(min-h-0 flex-1)。
       内側に max-h-[calc(84vh-3rem)] のような手計算を置くと、Modalの枠(54px)との差ぶんだけ上限を超え、
       上下の画面余白(16vh)と合わせて画面全体にスクロールバーが出る。83vhは丸め誤差で100vhを1pxでも超えないための余裕。
       モバイル: Modal(全画面)本文のp-4を-mx-4/-mt-4で打ち消し、タブ帯を左右いっぱい・上端に張り付ける。
       下端のp-4(+セーフエリア)は残す。
       ナビ列(PC)・タブ帯(モバイル)は、検索入力とナビを1つの枠(PCは幅・罫線、モバイルはsticky)に入れる(Issue #211)。 -->
  <div
    class={mobileUi
      ? "-mx-4 -mt-4"
      : "-mx-4 -mb-4 flex min-h-0 flex-1 flex-col overflow-hidden rounded-b-[11px]"}
  >
    <div class={mobileUi ? "contents" : "flex min-h-0 flex-1 border-t border-border"}>
      <div
        class={mobileUi
          ? "sticky -top-4 z-10 border-b border-border bg-background"
          : "flex w-40 flex-none flex-col overflow-hidden border-r border-border bg-muted"}
      >
        <div class={mobileUi ? "px-3 pt-2" : "px-2 pt-2.5"}>
          <SettingsSearchBox bind:query bind:activeIndex {results} onselect={selectResult} />
        </div>
        <!-- デスクトップで検索中も、ナビのボタンは描画したまま見えなくして(invisible)ナビ列の高さを保ち、
             候補はその上に重ねる。候補だけに差し替えると、候補が少ないときにナビ列が縮み、モーダルの高さが
             入力のたびに伸び縮みする。 -->
        <div class={mobileUi ? "contents" : "relative flex min-h-0 flex-1 flex-col"}>
          <svelte:element
            this={mobileUi ? "div" : "nav"}
            bind:this={stripEl}
            class={mobileUi
              ? "flex gap-1 overflow-x-auto px-3 py-2 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
              : searching
                ? "invisible flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 py-2.5"
                : "flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 py-2.5"}
            aria-hidden={searching && !mobileUi ? true : undefined}
            role={mobileUi ? "tablist" : undefined}
            data-testid={mobileUi ? "settings-tab-strip" : undefined}
          >
            {#each nav as item (item.id)}
              <button
                type="button"
                role={mobileUi ? "tab" : undefined}
                aria-selected={mobileUi ? active === item.id : undefined}
                class={mobileUi
                  ? active === item.id
                    ? "flex-none rounded-md bg-primary px-3 py-2 text-sm whitespace-nowrap text-primary-foreground"
                    : "flex-none rounded-md px-3 py-2 text-sm whitespace-nowrap text-foreground"
                  : active === item.id
                    ? "rounded-md bg-primary px-2.5 py-2 text-left text-sm text-primary-foreground"
                    : "rounded-md px-2.5 py-2 text-left text-sm text-foreground hover:bg-background"}
                data-testid={`settings-tab-${item.id}`}
                onclick={() => (active = item.id)}
              >
                {item.label}
              </button>
            {/each}
          </svelte:element>
          {#if searching && !mobileUi}
            <div class="absolute inset-0 overflow-y-auto px-2 py-2.5">
              <SettingsSearchResults {results} {activeIndex} onselect={selectResult} />
            </div>
          {/if}
        </div>
      </div>
      <section
        class={mobileUi ? "min-w-0 px-4 py-4" : "min-w-0 flex-1 overflow-y-auto px-5 py-[18px]"}
        data-testid="settings-section"
      >
        <!-- モバイルで検索中は、結果を本文の位置に出す。本文は消さず隠す(未保存の入力を失わないため)。 -->
        <div class={searching && mobileUi ? "hidden" : "contents"}>
          {@render sections()}
        </div>
        {#if searching && mobileUi}
          <SettingsSearchResults {results} {activeIndex} onselect={selectResult} />
        {/if}
      </section>
    </div>
  </div>
</Modal>
