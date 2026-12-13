<script lang="ts">
  import SaveBar from "./SaveBar.svelte";
  import { app } from "../../lib/store.svelte";
  import { t } from "../../lib/i18n";
  import { normalizeUiLanguage, UI_LANGUAGES, type UiLanguage } from "../../lib/locale.svelte";
  import { PRESETS, THEME_VAR_KEYS, SYNTAX_VAR_KEYS } from "../../lib/theme";
  import { unicodeEmojiUrl, type EmojiStyle } from "../../lib/emoji";
  import type { CustomTheme, ThemeColors, CustomSyntaxTheme } from "../../bindings/tauri.gen";
  import { BUNDLED_SHIKI_THEMES } from "../../lib/shikiThemeList";
  import { X, Check, Pencil, Trash2, Plus } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { CUSTOM_CSS_MAX_BYTES, customCssBytes } from "../../lib/customCss";
  import { UI_SCALE_DEFAULT, UI_SCALE_MAX, UI_SCALE_MIN, UI_SCALE_STEP, snapUiScaleToStep } from "../../lib/uiScale";
  import { isIosPlatform, isMobilePlatform } from "../../lib/platform";

  let theme = $state(app.ui.theme);
  let codeHighlightTheme = $state(app.ui.codeHighlightTheme ?? "auto");
  let fontFamily = $state(app.ui.fontFamily ?? "");
  let emojiStyle = $state<EmojiStyle>((app.ui.emojiStyle as EmojiStyle) ?? "twemoji");
  let mfmAnimationEnabled = $state(app.ui.mfmAnimationEnabled ?? true);
  let lowBandwidth = $state(app.ui.lowBandwidth ?? false);
  let instanceTicker = $state(app.ui.instanceTicker ?? "remote");
  let catMode = $state(app.ui.catMode ?? "respect");
  let avatarRadius = $state(app.ui.avatarRadius ?? 20);
  let uiScale = $state(snapUiScaleToStep(app.ui.uiScale));
  let customCss = $state(app.ui.customCss ?? "");
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);
  const customCssTooLarge = $derived(customCssBytes(customCss) > CUSTOM_CSS_MAX_BYTES);

  const themes = $derived<{ id: string; label: string }[]>([
    { id: "auto", label: t("settings_appearance_theme_auto") },
    { id: "light", label: t("settings_appearance_theme_light") },
    { id: "dark", label: t("settings_appearance_theme_dark") },
  ]);

  const instanceTickerOptions = $derived<{ id: string; label: string }[]>([
    { id: "off", label: t("settings_appearance_ticker_off") },
    { id: "remote", label: t("settings_appearance_ticker_remote") },
    { id: "always", label: t("settings_appearance_ticker_always") },
  ]);

  const catModeOptions = $derived<{ id: string; label: string }[]>([
    { id: "respect", label: t("settings_appearance_cat_respect") },
    { id: "cat", label: t("settings_appearance_cat_all") },
    { id: "human", label: t("settings_appearance_cat_human") },
  ]);

  let uiLanguage = $state(normalizeUiLanguage(app.ui.uiLanguage));
  const uiLanguageLabels: Record<UiLanguage, () => string> = {
    auto: () => t("settings_appearance_ui_language_auto"),
    ja: () => t("settings_appearance_ui_language_ja"),
  };

  const emojiStyles = $derived<{ id: EmojiStyle; label: string }[]>([
    { id: "twemoji", label: "Twemoji" },
    { id: "fluentEmoji", label: "Fluent Emoji" },
    { id: "native", label: t("settings_appearance_emoji_native") },
  ]);
  function emojiPreviewUrl(style: EmojiStyle): string | null {
    return unicodeEmojiUrl("😺", style);
  }

  const fontPresets = $derived<{ label: string; value: string }[]>([
    { label: t("settings_appearance_font_default"), value: "" },
    { label: t("settings_appearance_font_yu_gothic"), value: '"Yu Gothic", "Hiragino Kaku Gothic ProN", sans-serif' },
    { label: t("settings_appearance_font_meiryo"), value: "Meiryo, sans-serif" },
    { label: t("settings_appearance_font_monospace"), value: 'ui-monospace, "Cascadia Code", "SF Mono", monospace' },
    { label: t("settings_appearance_font_mincho"), value: '"Yu Mincho", "Hiragino Mincho ProN", serif' },
  ]);

  // ---- カスタムテーマ(プリセット + ユーザー作成) ----
  const customThemes = $derived(app.ui.customThemes ?? []);
  const colorLabels = $derived<Record<keyof ThemeColors, string>>({
    surface1: t("settings_appearance_color_surface1"),
    surface2: t("settings_appearance_color_surface2"),
    surface3: t("settings_appearance_color_surface3"),
    border: t("settings_appearance_color_border"),
    text: t("settings_appearance_color_text"),
    textDim: t("settings_appearance_color_text_dim"),
    accent: t("settings_appearance_color_accent"),
    success: t("settings_appearance_color_success"),
    info: t("settings_appearance_color_info"),
    danger: t("settings_appearance_color_danger"),
    warning: t("settings_appearance_color_warning"),
  });
  const HEX_RE = /^#[0-9a-fA-F]{6}$/;
  function blankColors(): ThemeColors {
    return {
      surface1: "#1a1a1a",
      surface2: "#242424",
      surface3: "#2e2e2e",
      border: "#3a3a3a",
      text: "#eeeeee",
      textDim: "#999999",
      accent: "#7c5cff",
      success: "#22c55e",
      info: "#3b82f6",
      danger: "#ef4444",
      warning: "#eab308",
    };
  }
  let editingTheme = $state<CustomTheme | null>(null);
  let editErr = $state<string | null>(null);

  function startCreateTheme() {
    editingTheme = { id: crypto.randomUUID(), name: "", colors: blankColors() };
    editErr = null;
  }
  function startEditTheme(t: CustomTheme) {
    // success/info/danger/warning 追加前に作られたカスタムテーマは colors に無いことがあるため、
    // 既定値で埋めてから編集フォームへ渡す(undefinedのまま渡すとhex入力欄が空になる)。
    editingTheme = { id: t.id, name: t.name, colors: { ...blankColors(), ...t.colors } };
    editErr = null;
  }
  function cancelEditTheme() {
    editingTheme = null;
    editErr = null;
  }
  async function saveCustomTheme() {
    if (!editingTheme) return;
    if (!editingTheme.name.trim()) {
      editErr = t("settings_appearance_name_required");
      return;
    }
    for (const { key } of THEME_VAR_KEYS) {
      if (!HEX_RE.test(editingTheme.colors[key] ?? "")) {
        editErr = t("settings_appearance_color_format_error", { label: colorLabels[key] });
        return;
      }
    }
    const exists = customThemes.some((t) => t.id === editingTheme!.id);
    const next = exists
      ? customThemes.map((t) => (t.id === editingTheme!.id ? editingTheme! : t))
      : [...customThemes, editingTheme];
    await app.updateUiPrefs({ customThemes: next });
    editingTheme = null;
    editErr = null;
  }
  async function removeCustomTheme(id: string) {
    const next = customThemes.filter((t) => t.id !== id);
    // 削除対象が選択中のテーマなら、この1回の保存でthemeもautoへ戻す。
    // (theme はそのままにすると #applyTheme のフォールバックが二重保存を起こすため)
    const clearing = theme === `custom:${id}`;
    await app.updateUiPrefs({ customThemes: next, ...(clearing ? { theme: "auto" } : {}) });
    if (clearing) theme = "auto";
  }

  // ---- カスタムシンタックステーマ ----
  const customSyntaxThemes = $derived(app.ui.customSyntaxThemes ?? []);
  const syntaxColorLabels = $derived<Record<keyof CustomSyntaxTheme, string>>({
    id: "id",
    name: t("settings_appearance_syntax_name"),
    background: t("settings_appearance_syntax_background"),
    text: t("settings_appearance_syntax_text"),
    comment: t("settings_appearance_syntax_comment"),
    string: t("settings_appearance_syntax_string"),
    keyword: t("settings_appearance_syntax_keyword"),
    function: t("settings_appearance_syntax_function"),
    constant: t("settings_appearance_syntax_constant"),
    parameter: t("settings_appearance_syntax_parameter"),
    stringExpression: t("settings_appearance_syntax_string_expression"),
    punctuation: t("settings_appearance_syntax_punctuation"),
    link: t("settings_appearance_syntax_link"),
  });
  function blankSyntaxColors(): CustomSyntaxTheme {
    return {
      id: crypto.randomUUID(),
      name: "",
      background: "#1e1e1e",
      text: "#d4d4d4",
      comment: "#6a9955",
      string: "#ce9178",
      keyword: "#569cd6",
      function: "#dcdcaa",
      constant: "#b5cea8",
      parameter: "#9cdcfe",
      stringExpression: "#d7ba7d",
      punctuation: "#d4d4d4",
      link: "#569cd6",
    };
  }
  let editingSyntaxTheme = $state<CustomSyntaxTheme | null>(null);
  let syntaxEditErr = $state<string | null>(null);

  function startCreateSyntaxTheme() {
    editingSyntaxTheme = blankSyntaxColors();
    syntaxEditErr = null;
  }
  function startEditSyntaxTheme(t: CustomSyntaxTheme) {
    editingSyntaxTheme = { ...t };
    syntaxEditErr = null;
  }
  function cancelEditSyntaxTheme() {
    editingSyntaxTheme = null;
    syntaxEditErr = null;
  }
  async function saveCustomSyntaxTheme() {
    if (!editingSyntaxTheme) return;
    if (!editingSyntaxTheme.name.trim()) {
      syntaxEditErr = t("settings_appearance_name_required");
      return;
    }
    for (const { key } of SYNTAX_VAR_KEYS) {
      if (!HEX_RE.test(editingSyntaxTheme[key] ?? "")) {
        syntaxEditErr = t("settings_appearance_color_format_error", { label: syntaxColorLabels[key] });
        return;
      }
    }
    const exists = customSyntaxThemes.some((t) => t.id === editingSyntaxTheme!.id);
    const next = exists
      ? customSyntaxThemes.map((t) => (t.id === editingSyntaxTheme!.id ? editingSyntaxTheme! : t))
      : [...customSyntaxThemes, editingSyntaxTheme];
    await app.updateUiPrefs({ customSyntaxThemes: next });
    editingSyntaxTheme = null;
    syntaxEditErr = null;
  }
  async function removeCustomSyntaxTheme(id: string) {
    const next = customSyntaxThemes.filter((t) => t.id !== id);
    const clearing = codeHighlightTheme === `custom:${id}`;
    await app.updateUiPrefs({
      customSyntaxThemes: next,
      ...(clearing ? { codeHighlightTheme: "auto" } : {}),
    });
    if (clearing) codeHighlightTheme = "auto";
  }

  async function save() {
    err = null;
    saved = false;
    if (customCssTooLarge) {
      err = t("settings_appearance_custom_css_over_limit", { size: CUSTOM_CSS_MAX_BYTES / 1024 });
      return;
    }
    busy = true;
    try {
      // 編集した項目だけを渡す。保存は直列化され、最新の app.ui にマージされる(Issue #614)。
      await app.updateUiPrefs({
        theme,
        codeHighlightTheme,
        fontFamily,
        emojiStyle,
        mfmAnimationEnabled,
        lowBandwidth,
        instanceTicker,
        catMode,
        avatarRadius,
        uiScale,
        customCss,
        uiLanguage,
      });
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="mb-3.5 mt-0 text-base font-semibold">{t("settings_section_appearance")}</h3>

<div id="field-appearance-ui-language" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_ui_language")}</span>
  <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each UI_LANGUAGES as id (id)}
      <button
        type="button"
        class={uiLanguage === id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (uiLanguage = id)}
      >
        {uiLanguageLabels[id]()}
      </button>
    {/each}
  </div>
</div>

<div id="field-appearance-theme" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_theme")}</span>
  <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each themes as item (item.id)}
      <button
        type="button"
        class={theme === item.id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (theme = item.id)}
      >{item.label}</button>
    {/each}
  </div>
</div>

<div id="field-appearance-instance-ticker" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_instance_ticker")}</span>
  <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each instanceTickerOptions as item (item.id)}
      <button
        type="button"
        class={instanceTicker === item.id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (instanceTicker = item.id)}
      >{item.label}</button>
    {/each}
  </div>
  <p class="mb-4 mt-0 text-xs text-muted-foreground">
    {t("settings_appearance_instance_ticker_help")}
  </p>
</div>

<div id="field-appearance-nyaize" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_nyaize")}</span>
  <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each catModeOptions as item (item.id)}
      <button
        type="button"
        class={catMode === item.id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (catMode = item.id)}
      >{item.label}</button>
    {/each}
  </div>
  <p class="mb-4 mt-0 text-xs text-muted-foreground">
    {t("settings_appearance_nyaize_help")}
  </p>
</div>

<label id="field-appearance-avatar-radius" class="mb-2.5 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_avatar_radius_value", { percent: avatarRadius })}</span>
  <input class="w-full max-w-[320px] accent-primary" type="range" min="0" max="100" step="5" bind:value={avatarRadius} />
</label>
<p class="mb-2 mt-0 flex items-center gap-2 text-xs text-muted-foreground">
  {t("settings_appearance_preview_label")}
  <span
    class="inline-block h-8 w-8 flex-none bg-accent"
    style={`border-radius:${avatarRadius}%`}
  ></span>
</p>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  {t("settings_appearance_avatar_radius_help")}
</p>

<!-- iOS では UIスケールが効かない(lib/uiScale.ts)ので出さない。searchIndex の notIos と対。 -->
{#if !isIosPlatform}
  <label id="field-appearance-ui-scale" class="mb-2.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("settings_appearance_ui_scale_value", { percent: uiScale })}</span>
    <span class="flex items-center gap-2">
      <input
        class="w-full max-w-[320px] accent-primary"
        type="range"
        min={UI_SCALE_MIN}
        max={UI_SCALE_MAX}
        step={UI_SCALE_STEP}
        bind:value={uiScale}
      />
      <Button type="button" variant="outline" size="sm" onclick={() => (uiScale = UI_SCALE_DEFAULT)}>
        {t("settings_appearance_ui_scale_reset")}
      </Button>
    </span>
  </label>
  <p class="mb-4 mt-0 text-xs text-muted-foreground">
    {t("settings_appearance_ui_scale_help")}
    {#if !isMobilePlatform}
      {t("settings_appearance_ui_scale_help_columns")}
    {/if}
  </p>
{/if}

{#snippet swatchStrip(colors: ThemeColors)}
  <span class="flex h-[30px] w-full flex-none">
    {#each THEME_VAR_KEYS as v (v.key)}
      <span class="h-full flex-1" style={`background:${colors[v.key]}`}></span>
    {/each}
  </span>
{/snippet}

<div id="field-appearance-presets" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_presets")}</span>
  <div class="grid grid-cols-[repeat(auto-fill,minmax(132px,1fr))] gap-2.5">
    {#each PRESETS as p (p.id)}
      {@const isActive = theme === `preset:${p.id}`}
      <button
        type="button"
        class={isActive
          ? "flex w-full flex-col overflow-hidden rounded-lg border border-primary bg-muted p-0 text-left text-sm text-foreground shadow-[0_0_0_1px_var(--accent)]"
          : "flex w-full flex-col overflow-hidden rounded-lg border border-border bg-muted p-0 text-left text-sm text-foreground hover:border-primary"}
        onclick={() => (theme = `preset:${p.id}`)}
      >
        {@render swatchStrip(p.colors)}
        <span class="flex items-center justify-between gap-1 px-2.5 py-[7px]">
          {p.name}
          {#if isActive}<Check size={12} class="flex-none text-primary" />{/if}
        </span>
      </button>
    {/each}
  </div>
</div>

<div id="field-appearance-custom-themes" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_custom_themes")}</span>
  <div class="grid grid-cols-[repeat(auto-fill,minmax(132px,1fr))] gap-2.5">
    {#each customThemes as item (item.id)}
      {@const isActive = theme === `custom:${item.id}`}
      <div class="flex flex-col gap-1">
        <button
          type="button"
          class={isActive
            ? "flex w-full flex-col overflow-hidden rounded-lg border border-primary bg-muted p-0 text-left text-sm text-foreground shadow-[0_0_0_1px_var(--accent)]"
            : "flex w-full flex-col overflow-hidden rounded-lg border border-border bg-muted p-0 text-left text-sm text-foreground hover:border-primary"}
          onclick={() => (theme = `custom:${item.id}`)}
        >
          {@render swatchStrip(item.colors)}
          <span class="flex items-center justify-between gap-1 px-2.5 py-[7px]">
            {item.name}
            {#if isActive}<Check size={12} class="flex-none text-primary" />{/if}
          </span>
        </button>
        <div class="flex gap-1">
          <button type="button" class="flex flex-1 items-center justify-center rounded-md border border-border bg-muted py-[5px] text-muted-foreground hover:border-primary hover:text-primary" title={t("common_edit")} onclick={() => startEditTheme(item)}><Pencil size={12} /></button>
          <button type="button" class="flex flex-1 items-center justify-center rounded-md border border-border bg-muted py-[5px] text-muted-foreground hover:border-primary hover:text-primary" title={t("common_delete")} onclick={() => removeCustomTheme(item.id)}><Trash2 size={12} /></button>
        </div>
      </div>
    {/each}
  </div>
  <Button type="button" variant="outline" size="sm" class="mt-2" onclick={startCreateTheme}><Plus size={12} /> {t("common_create_new")}</Button>

  {#if editingTheme}
    <div class="mt-2.5 flex flex-col gap-2 rounded-lg border border-border bg-muted p-3">
      <input type="text" class="rounded-md border border-border bg-background px-2.5 py-[7px] font-[inherit] text-foreground" placeholder={t("settings_appearance_theme_name")} bind:value={editingTheme.name} />
      {#each THEME_VAR_KEYS as v (v.key)}
        <div class="flex items-center gap-2">
          <span class="w-20 flex-none text-sm text-muted-foreground">{colorLabels[v.key]}</span>
          <span class="h-[22px] w-[22px] flex-none rounded-md border border-border" style={`background:${editingTheme.colors[v.key]}`}></span>
          <input type="text" class="w-[100px] rounded-md border border-border bg-background px-2 py-[5px] font-[ui-monospace,monospace] text-sm text-foreground" bind:value={editingTheme.colors[v.key]} />
        </div>
      {/each}
      {#if editErr}<p class="mt-2 mb-0 text-sm text-destructive">{editErr}</p>{/if}
      <div class="mt-1 flex justify-end gap-2">
        <Button type="button" variant="outline" size="sm" onclick={cancelEditTheme}><X size={12} /> {t("common_cancel")}</Button>
        <Button type="button" size="sm" onclick={saveCustomTheme}>{t("settings_appearance_save_theme")}</Button>
      </div>
    </div>
  {/if}
</div>

<div id="field-appearance-code-theme" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_code_theme")}</span>
  <div class="grid grid-cols-[repeat(auto-fill,minmax(132px,1fr))] gap-2.5">
    <button
      type="button"
      class={codeHighlightTheme === "auto"
        ? "flex w-full flex-col overflow-hidden rounded-lg border border-primary bg-muted p-0 text-left text-sm text-foreground shadow-[0_0_0_1px_var(--accent)]"
        : "flex w-full flex-col overflow-hidden rounded-lg border border-border bg-muted p-0 text-left text-sm text-foreground hover:border-primary"}
      onclick={() => (codeHighlightTheme = "auto")}
    >
      <span class="flex items-center justify-between gap-1 px-2.5 py-[7px]">
        {t("settings_appearance_code_theme_auto")}
        {#if codeHighlightTheme === "auto"}<Check size={12} class="flex-none text-primary" />{/if}
      </span>
    </button>
    {#each BUNDLED_SHIKI_THEMES as item (item.id)}
      {@const isActive = codeHighlightTheme === `shiki:${item.id}`}
      <button
        type="button"
        class={isActive
          ? "flex w-full flex-col overflow-hidden rounded-lg border border-primary bg-muted p-0 text-left text-sm text-foreground shadow-[0_0_0_1px_var(--accent)]"
          : "flex w-full flex-col overflow-hidden rounded-lg border border-border bg-muted p-0 text-left text-sm text-foreground hover:border-primary"}
        onclick={() => (codeHighlightTheme = `shiki:${item.id}`)}
      >
        <span class="flex h-[30px] w-full flex-none">
          <span class="h-full flex-1" style={`background:${item.swatch.bg}`}></span>
          <span class="h-full flex-1" style={`background:${item.swatch.fg}`}></span>
          <span class="h-full flex-1" style={`background:${item.swatch.accent}`}></span>
        </span>
        <span class="flex items-center justify-between gap-1 px-2.5 py-[7px]">
          {item.label}
          {#if isActive}<Check size={12} class="flex-none text-primary" />{/if}
        </span>
      </button>
    {/each}
  </div>
</div>

<div id="field-appearance-syntax-themes" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_syntax_themes")}</span>
  <div class="grid grid-cols-[repeat(auto-fill,minmax(132px,1fr))] gap-2.5">
    {#each customSyntaxThemes as item (item.id)}
      {@const isActive = codeHighlightTheme === `custom:${item.id}`}
      <div class="flex flex-col gap-1">
        <button
          type="button"
          class={isActive
            ? "flex w-full flex-col overflow-hidden rounded-lg border border-primary bg-muted p-0 text-left text-sm text-foreground shadow-[0_0_0_1px_var(--accent)]"
            : "flex w-full flex-col overflow-hidden rounded-lg border border-border bg-muted p-0 text-left text-sm text-foreground hover:border-primary"}
          onclick={() => (codeHighlightTheme = `custom:${item.id}`)}
        >
          <span class="flex h-[30px] w-full flex-none">
            {#each SYNTAX_VAR_KEYS as v (v.key)}
              <span class="h-full flex-1" style={`background:${item[v.key]}`}></span>
            {/each}
          </span>
          <span class="flex items-center justify-between gap-1 px-2.5 py-[7px]">
            {item.name}
            {#if isActive}<Check size={12} class="flex-none text-primary" />{/if}
          </span>
        </button>
        <div class="flex gap-1">
          <button type="button" class="flex flex-1 items-center justify-center rounded-md border border-border bg-muted py-[5px] text-muted-foreground hover:border-primary hover:text-primary" title={t("common_edit")} onclick={() => startEditSyntaxTheme(item)}><Pencil size={12} /></button>
          <button type="button" class="flex flex-1 items-center justify-center rounded-md border border-border bg-muted py-[5px] text-muted-foreground hover:border-primary hover:text-primary" title={t("common_delete")} onclick={() => removeCustomSyntaxTheme(item.id)}><Trash2 size={12} /></button>
        </div>
      </div>
    {/each}
  </div>
  <Button type="button" variant="outline" size="sm" class="mt-2" onclick={startCreateSyntaxTheme}><Plus size={12} /> {t("common_create_new")}</Button>

  {#if editingSyntaxTheme}
    <div class="mt-2.5 flex flex-col gap-2 rounded-lg border border-border bg-muted p-3">
      <input type="text" class="rounded-md border border-border bg-background px-2.5 py-[7px] font-[inherit] text-foreground" placeholder={t("settings_appearance_theme_name")} bind:value={editingSyntaxTheme.name} />
      {#each SYNTAX_VAR_KEYS as v (v.key)}
        <div class="flex items-center gap-2">
          <span class="w-20 flex-none text-sm text-muted-foreground">{syntaxColorLabels[v.key]}</span>
          <span class="h-[22px] w-[22px] flex-none rounded-md border border-border" style={`background:${editingSyntaxTheme[v.key]}`}></span>
          <input type="text" class="w-[100px] rounded-md border border-border bg-background px-2 py-[5px] font-[ui-monospace,monospace] text-sm text-foreground" bind:value={editingSyntaxTheme[v.key]} />
        </div>
      {/each}
      {#if syntaxEditErr}<p class="mt-2 mb-0 text-sm text-destructive">{syntaxEditErr}</p>{/if}
      <div class="mt-1 flex justify-end gap-2">
        <Button type="button" variant="outline" size="sm" onclick={cancelEditSyntaxTheme}><X size={12} /> {t("common_cancel")}</Button>
        <Button type="button" size="sm" onclick={saveCustomSyntaxTheme}>{t("settings_appearance_save_theme")}</Button>
      </div>
    </div>
  {/if}
</div>

<div id="field-appearance-emoji-style" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_emoji_style")}</span>
  <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each emojiStyles as s (s.id)}
      <button
        type="button"
        class={emojiStyle === s.id
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (emojiStyle = s.id)}
      >
        {#if emojiPreviewUrl(s.id)}
          <img class="mr-1 h-[1.2em] w-[1.2em] object-contain align-[-0.25em]" src={emojiPreviewUrl(s.id)} alt="" />
        {/if}
        {s.label}
      </button>
    {/each}
  </div>
  <p class="mb-4 mt-0 flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
    {t("settings_appearance_emoji_style_help")}
    {#each ["😺", "👍", "🎉"] as c}
      {#if emojiPreviewUrl(emojiStyle)}
        <img class="h-[1.3em] w-[1.3em] object-contain" src={unicodeEmojiUrl(c, emojiStyle) ?? undefined} alt={c} />
      {:else}
        {c}
      {/if}
    {/each}
  </p>
</div>

<label id="field-appearance-low-bandwidth" class="mb-2 flex items-center gap-2 text-sm"
  ><input type="checkbox" bind:checked={lowBandwidth} /> {t("settings_appearance_low_bandwidth")}</label
>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  {t("settings_appearance_low_bandwidth_help_before")} <code>:name:</code> {t("settings_appearance_low_bandwidth_help_after")}
</p>

<label id="field-appearance-mfm-animation" class="mb-2 flex items-center gap-2 text-sm"
  ><input type="checkbox" bind:checked={mfmAnimationEnabled} /> {t("settings_appearance_mfm_animation")}</label
>
<p class="mb-4 mt-0 text-xs text-muted-foreground">
  {t("settings_appearance_mfm_animation_help")}
</p>

<div id="field-appearance-font" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_appearance_font")}</span>
  <div class="inline-flex w-fit overflow-hidden rounded-md border border-border">
    {#each fontPresets as p (p.value)}
      <button
        type="button"
        class={fontFamily === p.value
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (fontFamily = p.value)}
      >
        {p.label}
      </button>
    {/each}
  </div>
  <input
    type="text"
    class="mt-1.5 w-full rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground"
    placeholder={t("settings_appearance_font_placeholder")}
    bind:value={fontFamily}
  />
</div>
<p class="mb-4 mt-0 text-xs text-muted-foreground" style={fontFamily ? `font-family: ${fontFamily}` : undefined}>
  {t("settings_appearance_font_preview")}
</p>

<div id="field-appearance-custom-css" class="mb-4 flex flex-col gap-1.5 text-sm">
  <label for="custom-css-input" class="text-muted-foreground">{t("settings_appearance_custom_css")}</label>
  {#if app.safeMode}
    <p class="m-0 rounded-md border border-border bg-muted px-2.5 py-2 text-sm text-[var(--warning)]">
      {t("settings_appearance_safe_mode_notice")}
    </p>
  {/if}
  <textarea
    id="custom-css-input"
    class="min-h-[160px] w-full rounded-md border border-border bg-muted px-[9px] py-[7px] font-[ui-monospace,monospace] text-sm text-foreground"
    spellcheck="false"
    placeholder={t("settings_appearance_custom_css_placeholder")}
    bind:value={customCss}
  ></textarea>
  {#if customCssTooLarge}
    <p class="m-0 text-xs text-destructive" role="alert">
      {t("settings_appearance_custom_css_too_large", { size: CUSTOM_CSS_MAX_BYTES / 1024 })}
    </p>
  {/if}
  <p class="m-0 text-xs text-muted-foreground">
    {t("settings_appearance_custom_css_help_before")} <code>TSUMUGI_SAFE_MODE=1</code> {t("settings_appearance_custom_css_help_after")}
  </p>
</div>

<SaveBar {busy} {saved} {err} onsave={save} />
