<script lang="ts">
  import { t } from "../../lib/i18n";
  import { app } from "../../lib/store.svelte";
  import {
    ACTIONS,
    effectiveChord,
    prettyChord,
    eventToChord,
    isModifierOnly,
    type KeyAction,
  } from "../../lib/keymap";
  import { Button } from "$lib/components/ui/button";

  let capturing = $state<KeyAction | null>(null);
  let err = $state<string | null>(null);
  let busy = $state(false);

  const overrides = $derived(app.ui.keymap ?? {});
  const isCustom = (action: KeyAction) => overrides[action] !== undefined;

  // 追加で固定の操作（キーマップ外・変更不可）
  const fixed = $derived<{ combo: string; desc: string }[]>([
    { combo: "Ctrl / ⌘ + Enter", desc: t("settings_keys_fixed_post") },
    { combo: "Esc", desc: t("settings_keys_fixed_close") },
  ]);

  function startCapture(action: KeyAction) {
    err = null;
    capturing = action;
  }
  function cancel() {
    capturing = null;
  }

  // キャプチャ中は capture フェーズでキーを横取りして chord を確定する
  $effect(() => {
    if (!capturing) return;
    const action = capturing;
    const handler = (e: KeyboardEvent) => {
      if (isModifierOnly(e)) return; // 修飾キー単体は待つ
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        cancel();
        return;
      }
      void assign(action, eventToChord(e));
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  });

  async function assign(action: KeyAction, chord: string) {
    // Esc は予約（モーダル/ピッカーを閉じる）
    if (chord === "escape") {
      err = t("settings_keys_esc_reserved");
      return;
    }
    // 重複チェック（他アクションの実効キーと衝突しないか）
    const conflict = ACTIONS.find((a) => a.action !== action && effectiveChord(a.action, overrides) === chord);
    if (conflict) {
      err = t("settings_keys_conflict", { label: conflict.label() });
      return;
    }
    const next = { ...overrides };
    const def = ACTIONS.find((a) => a.action === action)!.default;
    if (chord === def) delete next[action];
    else next[action] = chord;
    await save(next);
    capturing = null;
  }

  async function resetOne(action: KeyAction) {
    const next = { ...overrides };
    delete next[action];
    await save(next);
  }
  async function resetAll() {
    await save({});
  }

  async function save(next: Record<string, string>) {
    err = null;
    busy = true;
    try {
      await app.setKeymap(next);
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<div id="field-keys-bindings" class="mb-2 flex items-center justify-between">
  <h3 class="m-0 text-base font-semibold">{t("settings_section_keys")}</h3>
  <Button type="button" variant="outline" size="xs" disabled={busy || Object.keys(overrides).length === 0} onclick={resetAll}>
    {t("settings_keys_reset_all")}
  </Button>
</div>
<p class="my-1.5 mb-2.5 text-xs text-muted-foreground">
  {t("settings_keys_help")}
</p>

<table class="my-1.5 w-full border-collapse text-sm">
  <tbody>
    {#each ACTIONS as a (a.action)}
      <tr>
        <td class="w-[34%] whitespace-nowrap border-b border-border px-1.5 py-[5px] align-middle">
          {#if capturing === a.action}
            <span class="text-sm text-primary">{t("settings_keys_waiting")}</span>
          {:else}
            <kbd class="inline-block rounded-md border border-b-2 border-border bg-muted px-[7px] py-0.5 font-[ui-monospace,monospace] text-sm">{prettyChord(effectiveChord(a.action, overrides))}</kbd>
            <!-- text-[0.68rem]はスタイルガイド(docs/design/style-guide.md §5)の対象外。極小バッジのため例外的に即値を維持。 -->
            {#if isCustom(a.action)}<span class="ml-1.5 text-[0.68rem] text-primary">{t("settings_keys_changed")}</span>{/if}
          {/if}
        </td>
        <td class="border-b border-border px-1.5 py-[5px] align-middle text-foreground">{a.label()}</td>
        <td class="w-[22%] whitespace-nowrap border-b border-border px-1.5 py-[5px] text-right align-middle">
          {#if capturing === a.action}
            <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground" onclick={cancel}>{t("common_cancel")}</button>
          {:else}
            <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground disabled:cursor-default disabled:opacity-40" disabled={busy} onclick={() => startCapture(a.action)}>{t("settings_keys_change")}</button>
            {#if isCustom(a.action)}
              <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground disabled:cursor-default disabled:opacity-40" disabled={busy} onclick={() => resetOne(a.action)}>{t("settings_keys_default")}</button>
            {/if}
          {/if}
        </td>
      </tr>
    {/each}
  </tbody>
</table>

{#if err}<p class="my-1.5 text-sm text-destructive">{err}</p>{/if}

<div class="mt-3.5">
  <div class="mb-0.5 text-xs text-muted-foreground">{t("settings_keys_fixed")}</div>
  <table class="my-1.5 w-full border-collapse text-sm">
    <tbody>
      {#each fixed as f (f.combo)}
        <tr>
          <td class="w-[34%] whitespace-nowrap border-b border-border px-1.5 py-[5px] align-middle"><kbd class="inline-block rounded-md border border-b-2 border-border bg-muted px-[7px] py-0.5 font-[ui-monospace,monospace] text-sm">{f.combo}</kbd></td>
          <td class="border-b border-border px-1.5 py-[5px] align-middle text-foreground">{f.desc}</td>
          <td class="w-[22%] whitespace-nowrap border-b border-border px-1.5 py-[5px] text-right align-middle"></td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
