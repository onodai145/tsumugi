<script lang="ts">
  import SaveBar from "./SaveBar.svelte";
  import { app } from "../../lib/store.svelte";

  let width = $state(app.ui.defaultColumnWidth);
  let uiMode = $state(app.ui.uiMode ?? "auto");
  let composePosition = $state(app.ui.composePosition ?? "top");
  let tabBarPosition = $state(app.ui.tabBarPosition ?? "top");
  let mediaThumbnailHeight = $state(app.ui.mediaThumbnailHeight ?? 200);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);

  // 投稿欄の見せ方(常時表示のPC版 or FAB+モーダルのモバイル版)を切り替える(Issue #51)。
  const uiModes: { id: string; label: string }[] = [
    { id: "auto", label: "OSに合わせる" },
    { id: "desktop", label: "PC版" },
    { id: "mobile", label: "モバイル版" },
  ];

  // PC版UIでの投稿欄の位置(Issue #548)。
  const composePositions: { id: string; label: string }[] = [
    { id: "top", label: "上" },
    { id: "bottom", label: "下" },
  ];

  // カラムのタブバーの位置(Issue #577)。PC版・モバイル版の両方に効く。
  const tabBarPositions: { id: string; label: string }[] = [
    { id: "top", label: "上" },
    { id: "bottom", label: "下" },
  ];

  async function save() {
    err = null;
    saved = false;
    busy = true;
    try {
      const w = Math.min(720, Math.max(220, Math.round(width) || 300));
      width = w;
      const thumbHeight = Math.min(600, Math.max(80, Math.round(mediaThumbnailHeight) || 200));
      mediaThumbnailHeight = thumbHeight;
      // 編集した項目だけを渡す。保存は直列化され、最新の app.ui にマージされる(Issue #614)。
      await app.updateUiPrefs({
        defaultColumnWidth: w,
        uiMode,
        composePosition,
        tabBarPosition,
        mediaThumbnailHeight: thumbHeight,
      });
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="mb-3.5 mt-0 text-base font-semibold">レイアウト</h3>

<div id="field-layout-ui-mode" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">UIモード</span>
  <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each uiModes as m (m.id)}
      <button
        type="button"
        class={uiMode === m.id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (uiMode = m.id)}
      >{m.label}</button>
    {/each}
  </div>
  <p class="mb-4 mt-0 text-xs text-muted-foreground">モバイル版は投稿欄がFAB+モーダルに、PC版は投稿欄が常時表示になります。</p>
</div>

<div id="field-layout-compose-position" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">投稿欄の位置</span>
  <div role="group" aria-label="投稿欄の位置" class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each composePositions as p (p.id)}
      <button
        type="button"
        aria-pressed={composePosition === p.id}
        class={composePosition === p.id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (composePosition = p.id)}
      >{p.label}</button>
    {/each}
  </div>
  <p class="mb-4 mt-0 text-xs text-muted-foreground">PC版の投稿欄を画面上部とカラムの下のどちらに置くかを選びます。モバイル版では使われません。</p>
</div>

<div id="field-layout-tabbar-position" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">タブバーの位置</span>
  <div role="group" aria-label="タブバーの位置" class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each tabBarPositions as p (p.id)}
      <button
        type="button"
        aria-pressed={tabBarPosition === p.id}
        class={tabBarPosition === p.id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (tabBarPosition = p.id)}
      >{p.label}</button>
    {/each}
  </div>
  <p class="mb-4 mt-0 text-xs text-muted-foreground">各カラムのタブバーをカラムの上と下のどちらに置くかを選びます。PC版・モバイル版の両方に適用されます。</p>
</div>

<label id="field-layout-column-width" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">新規カラムの既定幅(px, 220〜720)</span>
  <input class="w-[140px] rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground" type="number" min="220" max="720" step="10" bind:value={width} />
</label>
<p class="mb-4 mt-0 text-xs text-muted-foreground">既定幅は次に追加するカラムから適用されます。既存カラムはカラム端のドラッグで個別調整できます。</p>

<label id="field-layout-media-thumb-height" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">メディアサムネイルの高さ上限(px, 80〜600)</span>
  <input class="w-[140px] rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground" type="number" min="80" max="600" step="20" bind:value={mediaThumbnailHeight} />
</label>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  ノートに添付された画像/動画のサムネイル最大高さです。小さくするとノートを詰めて表示でき、
  大きくすると画像を大きく見られます。
</p>

<SaveBar {busy} {saved} {err} onsave={save} />
