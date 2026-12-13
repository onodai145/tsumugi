<script lang="ts">
  import { t } from "../lib/i18n";
  import type { PaneChild, PaneNode } from "../bindings/tauri.gen";
  import type { TabView } from "../lib/store.svelte";
  import { app } from "../lib/store.svelte";
  import { pageOrder } from "../lib/swipeNav";
  import { resolveSettledIndex } from "../lib/scrollSnapIndex";
  import Column from "./Column.svelte";
  import Pane from "./Pane.svelte";

  let {
    node,
    onAddTab,
    onEditTab,
    onEditGroup,
    onSplitDown,
    onSplitRight,
    stretch = false,
    root = false,
    onRowScrollElement,
  }: {
    node: PaneNode;
    onAddTab: (groupId: string) => void;
    onEditTab: (tab: TabView) => void;
    onEditGroup: (groupId: string) => void;
    onSplitDown: (groupId: string) => void;
    onSplitRight: (groupId: string) => void;
    stretch?: boolean;
    // このPane呼び出しがApp.svelteからの最上位呼び出し(node={app.paneRoot})かどうか。
    // trueのときのみ、row描画時にカラム間Scroll Snap(Issue #296)を有効化する。
    // ネストしたSplit用の再帰呼び出しではデフォルトのfalseのまま渡さない(Task 1の
    // topLevelLeafGroupIdsのスコープ決定と揃える: ネストしたSplit自体はスワイプ先にしない)。
    root?: boolean;
    // root=trueのときのみ、実際に横スクロールするDOM要素(row描画時の内側div)を
    // 呼び出し元(App.svelte)へ伝える。App.svelte側のフォーカス変更時の再センタリング
    // effectが、この要素を参照してscrollLeftを合わせ直すために使う。
    onRowScrollElement?: (el: HTMLElement | null) => void;
  } = $props();

  // モバイル版: カラム間の横スワイプをCSS Scroll Snapで実現する(Issue #296)。
  // root=trueのrow描画(App.svelteの最上位呼び出し)でのみ意味を持つ。ネストした
  // Split内の再帰呼び出しではrootがfalseのため、以下のハンドラは全て早期returnする。
  let rowScrollEl = $state<HTMLElement | null>(null);
  let columnSettleTimer: ReturnType<typeof setTimeout> | null = null;
  const supportsScrollEnd = typeof window !== "undefined" && "onscrollend" in window;

  $effect(() => {
    if (root) onRowScrollElement?.(rowScrollEl);
  });

  function onRowSettled() {
    if (!root || !app.useMobileUi() || !rowScrollEl || rowScrollEl.clientWidth <= 0) return;
    const order = pageOrder(app.paneRoot);
    if (order.length === 0) return;
    const idx = resolveSettledIndex(rowScrollEl.scrollLeft, rowScrollEl.clientWidth, order.length);
    const groupId = order[idx];
    // ネストしたsplitのページ(null)に着地した場合はフォーカス対象が無いためスキップする。
    if (groupId && groupId !== app.focusedGroupId) app.focusColumn(groupId);
  }

  function onRowScroll() {
    if (!root) return;
    if (supportsScrollEnd) return;
    if (columnSettleTimer) clearTimeout(columnSettleTimer);
    columnSettleTimer = setTimeout(onRowSettled, 120);
  }

  // Row内のネストしたSplit子の幅(px)ドラッグリサイズ。Leaf子はColumn.svelte自身の
  // ハンドル(group.width)を使うのでここでは扱わない。
  let rowResizing = $state<{ nodeId: string; startX: number; startW: number } | null>(null);

  function onRowSplitResizeDown(e: PointerEvent, child: PaneChild) {
    rowResizing = { nodeId: child.node.id, startX: e.clientX, startW: child.size ?? 300 };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function onRowSplitResizeMove(e: PointerEvent, child: PaneChild) {
    if (!rowResizing || rowResizing.nodeId !== child.node.id) return;
    if (e.buttons === 0) {
      rowResizing = null;
      return;
    }
    child.size = Math.min(720, Math.max(220, rowResizing.startW + (e.clientX - rowResizing.startX)));
  }
  function onRowSplitResizeUp(child: PaneChild) {
    if (!rowResizing || rowResizing.nodeId !== child.node.id) return;
    rowResizing = null;
    void app.resizePane(child.node.id, child.size ?? 300);
  }

  // Column分割の境界(children[i]とchildren[i+1]の間)のペアドラッグリサイズ。
  // 2子の合計ウェイトを保ったまま、ポインタのY移動量をpx→ウェイトに変換して増減させる。
  const MIN_COLUMN_PANE_PX = 60;
  let colResizing = $state<{
    a: PaneChild;
    b: PaneChild;
    startY: number;
    startHeightA: number;
    startHeightB: number;
    startSizeA: number;
    startSizeB: number;
  } | null>(null);

  function onColSplitResizeDown(e: PointerEvent, a: PaneChild, b: PaneChild) {
    const boundary = e.currentTarget as HTMLElement;
    const elA = boundary.previousElementSibling as HTMLElement | null;
    const elB = boundary.nextElementSibling as HTMLElement | null;
    if (!elA || !elB) return;
    const heightA = elA.getBoundingClientRect().height;
    const heightB = elB.getBoundingClientRect().height;
    // auto解除時は、child.sizeの既定フォールバック(50)ではなく実測の高さから
    // コンテナ全体に対する実際のシェア(%)を算出して固定化する。兄弟が3つ以上いる
    // Column分割では、autoの子はflex:1 1 0で残り領域を均等に分け合っているため、
    // 均等割りでない実際のシェアを使わないと、固定化した瞬間に他のauto兄弟が
    // 不当に圧迫される(Issue #275)。
    const containerHeight = boundary.parentElement?.getBoundingClientRect().height ?? 0;
    if (a.auto) {
      if (containerHeight > 0) a.size = (heightA / containerHeight) * 100;
      a.auto = false;
      void app.setPaneAuto(a.node.id, false);
    }
    if (b.auto) {
      if (containerHeight > 0) b.size = (heightB / containerHeight) * 100;
      b.auto = false;
      void app.setPaneAuto(b.node.id, false);
    }
    colResizing = {
      a,
      b,
      startY: e.clientY,
      startHeightA: heightA,
      startHeightB: heightB,
      startSizeA: a.size ?? 50,
      startSizeB: b.size ?? 50,
    };
    boundary.setPointerCapture(e.pointerId);
  }
  function onColSplitResizeMove(e: PointerEvent) {
    if (!colResizing) return;
    if (e.buttons === 0) {
      colResizing = null;
      return;
    }
    const { a, b, startY, startHeightA, startHeightB, startSizeA, startSizeB } = colResizing;
    const totalPx = startHeightA + startHeightB;
    const totalWeight = startSizeA + startSizeB;
    if (totalPx < 2 * MIN_COLUMN_PANE_PX || totalWeight <= 0) return;
    const deltaY = e.clientY - startY;
    const newHeightA = Math.min(totalPx - MIN_COLUMN_PANE_PX, Math.max(MIN_COLUMN_PANE_PX, startHeightA + deltaY));
    const weightPerPx = totalWeight / totalPx;
    a.size = newHeightA * weightPerPx;
    b.size = totalWeight - a.size;
  }
  function onColSplitResizeUp() {
    if (!colResizing) return;
    const { a, b } = colResizing;
    colResizing = null;
    void app.resizePane(a.node.id, a.size ?? 50);
    void app.resizePane(b.node.id, b.size ?? 50);
  }
</script>

{#if node.type === "leaf"}
  {@const group = app.groups.find((g) => g.id === node.groupId)}
  {#if group}
    <Column {group} {onAddTab} {onEditTab} {onEditGroup} {onSplitDown} {onSplitRight} {stretch} />
  {/if}
{:else if node.direction === "row"}
  <!-- flex-auto(flex:1 1 auto)は親(.columns、flex-direction:row)のflex子として残り幅
       いっぱいに広がるために必須。flex-1(flex:1 1 0)だとコンテンツ幅にshrink-to-fitし、
       内部のauto幅Columnがビューポート幅ではなく縮んだ幅を基準に均等割りしようとして破綻する
       (ウィンドウ幅を変えるたびbroken widthが変わって見えるのはこれが原因)。 -->
  <div
    class="flex flex-auto min-w-0 h-full overflow-x-auto"
    class:mobile-scroll-snap={app.useMobileUi()}
    style:scroll-snap-type={root && app.useMobileUi() ? "x mandatory" : undefined}
    bind:this={rowScrollEl}
    onscroll={onRowScroll}
    onscrollend={onRowSettled}
  >
    {#each node.children as child (child.node.id)}
      {#if child.node.type === "leaf"}
        <!-- Leafの幅は今まで通りColumn.svelte側(ColumnGroup.width/auto)が決める。
             child.size/autoは(このSliceでは)Leafの実際の幅とは同期していないため、
             ここでラップして使うと二重管理・食い違いの原因になる。 -->
        <Pane node={child.node} {onAddTab} {onEditTab} {onEditGroup} {onSplitDown} {onSplitRight} />
      {:else}
        <!-- ネストしたSplit(例: 下に分割された塊)にはColumn.svelteに相当する幅指定元が
             無いため、PaneChild.size/autoをそのままflex指定に使う。モバイルでは、
             カラム間Scroll Snap(root側のこのdiv)がchild数=topLevelLeafGroupIds+ネストSplitの
             DOM子数という前提で等幅ページングするため、ネストしたSplit自身も他のカラムと
             同じ1ページ分の幅を占有させる必要がある(Issue #296 Finding 2)。
             topLevelLeafGroupIdsはこのSplit自体をスワイプ先の候補には含めない
             (スコープはTask 1のまま不変)が、幅だけは合わせておかないと、この後に
             続くトップレベルカラムのインデックス計算がずれる。 -->
        <div
          class="relative flex flex-col h-full min-h-0 min-w-0"
          style={app.useMobileUi()
            ? "flex:0 0 100%;width:100%;min-width:0"
            : child.auto
              ? "flex:1 1 0;min-width:220px"
              : `flex:0 0 ${child.size}px`}
          style:scroll-snap-align={app.useMobileUi() ? "start" : undefined}
          style:scroll-snap-stop={app.useMobileUi() ? "always" : undefined}
        >
          <Pane node={child.node} {onAddTab} {onEditTab} {onEditGroup} {onSplitDown} {onSplitRight} />
          {#if !child.auto}
            <div
              class="absolute right-[-3px] top-0 h-full w-1.5 cursor-col-resize hover:bg-[color-mix(in_srgb,var(--color-primary)_40%,transparent)]"
              style="z-index:5"
              onpointerdown={(e) => onRowSplitResizeDown(e, child)}
              onpointermove={(e) => onRowSplitResizeMove(e, child)}
              onpointerup={() => onRowSplitResizeUp(child)}
              role="separator"
              aria-label={t("column_resize_width")}
            ></div>
          {/if}
        </div>
      {/if}
    {/each}
  </div>
{:else}
  <div class="flex flex-col flex-auto h-full min-h-0">
    {#each node.children as child, i (child.node.id)}
      <div class="relative flex flex-col min-h-0 min-w-0" style={child.auto ? "flex:1 1 0" : `flex:0 0 ${child.size}%`}>
        <Pane node={child.node} {onAddTab} {onEditTab} {onEditGroup} {onSplitDown} {onSplitRight} stretch={true} />
      </div>
      {#if i < node.children.length - 1}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="h-1.5 flex-none cursor-row-resize hover:bg-[color-mix(in_srgb,var(--color-primary)_40%,transparent)]"
          onpointerdown={(e) => onColSplitResizeDown(e, child, node.children[i + 1])}
          onpointermove={onColSplitResizeMove}
          onpointerup={onColSplitResizeUp}
          role="separator"
          aria-label={t("column_resize_height")}
        ></div>
      {/if}
    {/each}
  </div>
{/if}
