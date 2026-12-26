<script lang="ts">
  import { t } from "../../lib/i18n";
  import { app } from "../../lib/store.svelte";
  import {
    ACTIONS,
    chordProblem,
    effectiveChord,
    eventToChord,
    isModifierOnly,
    isPluginAction,
    parsePluginAction,
    pluginAction,
    prettyChord,
    type KeyAction,
    type PluginKind,
  } from "../../lib/keymap";
  import { livePluginItems, plugins } from "../../lib/plugins.svelte";
  import { Button } from "$lib/components/ui/button";

  /// 一覧の 1 行。`on` はプラグインの操作の対象の種類(組み込みの操作は null)。
  type Row = { action: KeyAction; label: string; chord: string | null; custom: boolean; on: PluginKind | null };

  let capturing = $state<KeyAction | null>(null);
  let err = $state<string | null>(null);
  let busy = $state(false);

  const overrides = $derived(app.ui.keymap ?? {});

  const builtinRows = $derived<Row[]>(
    ACTIONS.map((a) => ({
      action: a.action,
      label: a.label(),
      chord: effectiveChord(a.action, overrides),
      custom: overrides[a.action] !== undefined,
      on: null,
    })),
  );
  // プラグインの操作(Issue #559)。今動かせるものだけ。無効・削除したプラグインの割り当ては、残すが出さない。
  const pluginRows = $derived<Row[]>(
    livePluginItems().map((i) => {
      const action = pluginAction(i.pluginId, i.actionId);
      return {
        action,
        label: t("settings_keys_plugin_label", { plugin: i.pluginName, action: i.label }),
        chord: overrides[action] ?? null,
        custom: overrides[action] !== undefined,
        on: i.on,
      };
    }),
  );

  // 一覧に出ない(無効・削除したプラグインの)保存済みの割り当て。残すが、重複の確認には含める。
  function hiddenLabel(action: string): string {
    const p = parsePluginAction(action);
    if (!p) return action;
    const plugin = plugins.list.find((x) => x.id === p.pluginId);
    const a = plugin?.actions.find((x) => x.id === p.actionId);
    return plugin && a
      ? t("settings_keys_plugin_label", { plugin: plugin.name, action: a.label })
      : `${p.pluginId}/${p.actionId}`;
  }
  const hiddenPluginRows = $derived<Row[]>(
    Object.entries(overrides).flatMap(([name, chord]) =>
      isPluginAction(name) && !pluginRows.some((r) => r.action === name)
        ? [{ action: name, label: hiddenLabel(name), chord, custom: true, on: null } satisfies Row]
        : [],
    ),
  );
  // 「すべて既定に戻す」で戻せる(一覧に見えている)割り当てがあるか。
  const hasVisibleCustom = $derived(builtinRows.some((r) => r.custom) || pluginRows.some((r) => r.custom));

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
      const row = [...builtinRows, ...pluginRows].find((r) => r.action === action);
      if (row) void assign(row, eventToChord(e));
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  });

  async function assign(row: Row, chord: string) {
    // Esc は予約（モーダル/ピッカーを閉じる）
    if (chord === "escape") {
      err = t("settings_keys_esc_reserved");
      return;
    }
    // プラグインの操作: 投稿欄は修飾キー必須、文字編集と投稿のキーは不可
    if (row.on) {
      const problem = chordProblem(chord, row.on);
      if (problem) {
        err = t(problem === "needs-modifier" ? "settings_keys_need_modifier" : "settings_keys_edit_reserved");
        return;
      }
    }
    // 重複チェック（他アクションの実効キーと衝突しないか）
    const conflict = [...builtinRows, ...pluginRows, ...hiddenPluginRows].find(
      (r) => r.action !== row.action && r.chord === chord,
    );
    if (conflict) {
      err = t("settings_keys_conflict", { label: conflict.label });
      return;
    }
    const next = { ...overrides };
    const def = row.on ? null : ACTIONS.find((a) => a.action === row.action)!.default;
    if (chord === def) delete next[row.action];
    else next[row.action] = chord;
    await save(next);
    capturing = null;
  }

  async function resetOne(action: KeyAction) {
    const next = { ...overrides };
    delete next[action];
    await save(next);
  }
  async function resetAll() {
    // 見えない(無効・削除したプラグインの)割り当ては残す。再び有効にしたとき、元のキーで動く。
    await save(Object.fromEntries(hiddenPluginRows.flatMap((r) => (r.chord ? [[r.action, r.chord]] : []))));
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
  <Button type="button" variant="outline" size="xs" disabled={busy || !hasVisibleCustom} onclick={resetAll}>
    {t("settings_keys_reset_all")}
  </Button>
</div>
<p class="my-1.5 mb-2.5 text-xs text-muted-foreground">
  {t("settings_keys_help")}
</p>

{#snippet keyRow(r: Row)}
  <tr>
    <td class="w-[34%] whitespace-nowrap border-b border-border px-1.5 py-[5px] align-middle">
      {#if capturing === r.action}
        <span class="text-sm text-primary">{t("settings_keys_waiting")}</span>
      {:else if r.chord}
        <kbd class="inline-block rounded-md border border-b-2 border-border bg-muted px-[7px] py-0.5 font-[ui-monospace,monospace] text-sm">{prettyChord(r.chord)}</kbd>
        <!-- text-[0.68rem]はスタイルガイド(docs/design/style-guide.md §5)の対象外。極小バッジのため例外的に即値を維持。 -->
        {#if r.custom && !r.on}<span class="ml-1.5 text-[0.68rem] text-primary">{t("settings_keys_changed")}</span>{/if}
      {:else}
        <span class="text-sm text-muted-foreground">{t("settings_keys_unassigned")}</span>
      {/if}
    </td>
    <td class="border-b border-border px-1.5 py-[5px] align-middle text-foreground">{r.label}</td>
    <td class="w-[22%] whitespace-nowrap border-b border-border px-1.5 py-[5px] text-right align-middle">
      {#if capturing === r.action}
        <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground" onclick={cancel}>{t("common_cancel")}</button>
      {:else}
        <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground disabled:cursor-default disabled:opacity-40" disabled={busy} onclick={() => startCapture(r.action)}>{t("settings_keys_change")}</button>
        {#if r.custom}
          <button type="button" class="ml-1 rounded-md border border-border bg-background px-2.5 py-[3px] text-xs text-foreground disabled:cursor-default disabled:opacity-40" disabled={busy} onclick={() => resetOne(r.action)}>{r.on ? t("settings_keys_unassign") : t("settings_keys_default")}</button>
        {/if}
      {/if}
    </td>
  </tr>
{/snippet}

<table class="my-1.5 w-full border-collapse text-sm">
  <tbody>
    {#each builtinRows as r (r.action)}
      {@render keyRow(r)}
    {/each}
  </tbody>
</table>

{#if pluginRows.length > 0}
  <h4 class="mb-1 mt-3.5 text-sm font-semibold">{t("settings_keys_plugins")}</h4>
  <table class="my-1.5 w-full border-collapse text-sm">
    <tbody>
      {#each pluginRows as r (r.action)}
        {@render keyRow(r)}
      {/each}
    </tbody>
  </table>
{/if}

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
