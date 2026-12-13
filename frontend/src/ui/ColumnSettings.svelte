<script lang="ts">
  import { t } from "../lib/i18n";
  import { app } from "../lib/store.svelte";
  import Modal from "./Modal.svelte";

  // カラム(視覚カラム)自体の設定。タブ設定とは別に、グリップのダブルクリックで開く。
  let { groupId, onclose }: { groupId: string; onclose: () => void } = $props();

  const group = $derived(app.groups.find((g) => g.id === groupId));

  function setAuto(auto: boolean) {
    if (groupId) void app.setGroupAuto(groupId, auto);
  }

  function setWidth(w: number) {
    if (!groupId || !Number.isFinite(w)) return;
    const clamped = Math.min(720, Math.max(220, Math.round(w)));
    app.setGroupWidthLocal(groupId, clamped);
    void app.persistGroupWidth(groupId, clamped);
  }

  const paneCtx = $derived(groupId ? app.paneColumnContext(groupId) : null);

  function setHeightPercent(p: number) {
    if (!paneCtx || !Number.isFinite(p)) return;
    const clamped = Math.min(95, Math.max(5, Math.round(p)));
    void app.resizePane(paneCtx.nodeId, clamped);
  }

  function setHeightAuto(auto: boolean) {
    if (!paneCtx) return;
    void app.setPaneAuto(paneCtx.nodeId, auto);
  }

  // 縦分割されたブロック全体の幅(Row内でこのグループを含むSplit自身の幅)。
  // 一度も分割していない普通のカラムなら isLeaf=true になり、既存のColumnGroup.width
  // ベースの幅UIをそのまま使う(こちらは触らない)。
  const rowSlot = $derived(groupId ? app.paneRowSlotContext(groupId) : null);

  function setBlockWidth(w: number) {
    if (!rowSlot || rowSlot.isLeaf || !Number.isFinite(w)) return;
    const clamped = Math.min(720, Math.max(220, Math.round(w)));
    void app.resizePane(rowSlot.nodeId, clamped);
  }

  function setBlockAuto(auto: boolean) {
    if (!rowSlot || rowSlot.isLeaf) return;
    void app.setPaneAuto(rowSlot.nodeId, auto);
  }
</script>

<Modal title={t("column_settings")} {onclose} width="360px">
  {#if group}
    {#if rowSlot?.isLeaf}
      <div class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">{t("column_settings_width")}</span>
        <label class="flex items-center gap-1.5 text-sm">
          <input
            type="radio"
            name="width-mode"
            class="accent-primary"
            checked={!group.auto}
            onchange={() => setAuto(false)}
          /> {t("column_settings_width_fixed_drag")}
        </label>
        <label class="flex items-center gap-1.5 text-sm">
          <input
            type="radio"
            name="width-mode"
            class="accent-primary"
            checked={group.auto}
            onchange={() => setAuto(true)}
          /> {t("column_settings_width_auto")}
        </label>
      </div>

      {#if !group.auto}
        <label class="mt-2.5 flex flex-col gap-1 text-sm">
          <span class="text-muted-foreground">{t("column_settings_width_px")}</span>
          <input
            class="w-[100px] rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
            type="number"
            min="220"
            max="720"
            value={group.width}
            onchange={(e) => setWidth(Number((e.currentTarget as HTMLInputElement).value))}
          />
        </label>
      {/if}
    {:else if rowSlot}
      <div class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">{t("column_settings_block_width")}</span>
        <label class="flex items-center gap-1.5 text-sm">
          <input
            type="radio"
            name="block-width-mode"
            class="accent-primary"
            checked={!rowSlot.auto}
            onchange={() => setBlockAuto(false)}
          /> {t("column_settings_fixed")}
        </label>
        <label class="flex items-center gap-1.5 text-sm">
          <input
            type="radio"
            name="block-width-mode"
            class="accent-primary"
            checked={rowSlot.auto}
            onchange={() => setBlockAuto(true)}
          /> {t("column_settings_width_auto")}
        </label>
      </div>

      {#if !rowSlot.auto}
        <label class="mt-2.5 flex flex-col gap-1 text-sm">
          <span class="text-muted-foreground">{t("column_settings_width_px")}</span>
          <input
            class="w-[100px] rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
            type="number"
            min="220"
            max="720"
            value={Math.round(rowSlot.size)}
            onchange={(e) => setBlockWidth(Number((e.currentTarget as HTMLInputElement).value))}
          />
        </label>
      {/if}
    {/if}

    {#if paneCtx}
      <div class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">{t("column_settings_height")}</span>
        <label class="flex items-center gap-1.5 text-sm">
          <input
            type="radio"
            name="height-mode"
            class="accent-primary"
            checked={!paneCtx.auto}
            onchange={() => setHeightAuto(false)}
          /> {t("column_settings_fixed")}
        </label>
        <label class="flex items-center gap-1.5 text-sm">
          <input
            type="radio"
            name="height-mode"
            class="accent-primary"
            checked={paneCtx.auto}
            onchange={() => setHeightAuto(true)}
          /> {t("column_settings_height_auto")}
        </label>
      </div>

      {#if !paneCtx.auto}
        <label class="mt-2.5 flex flex-col gap-1 text-sm">
          <span class="text-muted-foreground">{t("column_settings_height_percent")}</span>
          <input
            class="w-[100px] rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
            type="number"
            min="5"
            max="95"
            value={Math.round(paneCtx.size)}
            onchange={(e) => setHeightPercent(Number((e.currentTarget as HTMLInputElement).value))}
          />
        </label>
      {/if}
    {/if}
  {/if}
</Modal>
