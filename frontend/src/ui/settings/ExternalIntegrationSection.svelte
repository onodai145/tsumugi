<script lang="ts">
  import { t } from "../../lib/i18n";
  import { onMount } from "svelte";
  import SaveBar from "./SaveBar.svelte";
  import { app } from "../../lib/store.svelte";
  import { commands, unwrap } from "../../lib/ipc";
  import { validateSearchEngineUrl, validateSummalyProxyUrl } from "../../lib/externalUrl";
  import { SEARCH_ENGINE_PRESETS, DEFAULT_SEARCH_ENGINE_URL } from "../../lib/searchEngine";
  import { TRANSLATE_LANG_PRESETS, isLocalTranslateEngine, normalizeTranslateLang } from "../../lib/translateLang";
  import Dropdown from "../Dropdown.svelte";
  import LocalModelCard from "./LocalModelCard.svelte";

  let searchEngineUrl = $state(app.ui.searchEngineUrl ?? DEFAULT_SEARCH_ENGINE_URL);
  let urlPreviewEnabled = $state(app.ui.urlPreviewEnabled ?? true);
  let summalyProxyUrl = $state(app.ui.summalyProxyUrl ?? "");
  let translateTargetLang = $state(normalizeTranslateLang(app.ui.translateTargetLang));
  // プリセットに無い保存値は、保存で上書きして消さないよう選択肢の末尾に足す。
  const translateLangOptions = $derived(
    (TRANSLATE_LANG_PRESETS.some((p) => p.code === translateTargetLang)
      ? TRANSLATE_LANG_PRESETS
      : [...TRANSLATE_LANG_PRESETS, { code: translateTargetLang, label: translateTargetLang }]
    ).map((o) => ({ value: o.code, label: o.label })),
  );
  // 翻訳エンジン(Issue #603)。保存値は「local だけがローカル、それ以外はサーバー」(Rust の effective_translate_engine と同じ規則)に整える。
  const TRANSLATE_ENGINE_OPTIONS = $derived([
    { value: "server", label: t("settings_external_translate_server") },
    { value: "local", label: t("settings_external_translate_local") },
  ]);
  let translateEngine = $state(isLocalTranslateEngine(app.ui.translateEngine) ? "local" : "server");
  // 翻訳先が PLaMo の対応言語か。判定は Rust(lang::to_plamo_lang)に一本化している。失敗したら対応扱い(注記を出さない)。
  let langSupported = $state(true);
  $effect(() => {
    const lang = translateTargetLang;
    let stale = false;
    void (async () => {
      try {
        const v = await unwrap(commands.isTranslateLangSupported(lang));
        if (!stale) langSupported = v;
      } catch {
        if (!stale) langSupported = true;
      }
    })();
    return () => {
      stale = true;
    };
  });
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);
  // 取得先が設定ファイルのインポートで入った値のままか。真のとき注意文を出し、保存すると利用者の設定として扱う。
  let summalyImported = $state(false);
  onMount(async () => {
    try {
      summalyImported = (await unwrap(commands.getSummalyProxyImported())) === true;
    } catch {
      summalyImported = false;
    }
  });

  async function save() {
    err = null;
    saved = false;
    const searchUrl = searchEngineUrl.trim() || DEFAULT_SEARCH_ENGINE_URL;
    const proxyUrl = summalyProxyUrl.trim();
    const searchErr = validateSearchEngineUrl(searchUrl);
    if (searchErr) {
      err = t("settings_external_search_url_error", { message: searchErr });
      return;
    }
    const proxyErr = validateSummalyProxyUrl(proxyUrl);
    if (proxyErr) {
      err = t("settings_external_proxy_url_error", { message: proxyErr });
      return;
    }
    busy = true;
    try {
      // 編集した項目だけを渡す。保存は直列化され、最新の app.ui にマージされる(Issue #614)。
      await app.updateUiPrefs({
        searchEngineUrl: searchUrl,
        urlPreviewEnabled,
        summalyProxyUrl: proxyUrl,
        translateTargetLang: normalizeTranslateLang(translateTargetLang),
        translateEngine,
      });
      // インポート由来の取得先は、この保存で利用者が設定した値として扱う。
      if (summalyImported) {
        await unwrap(commands.trustSummalyProxy(proxyUrl));
        summalyImported = false;
      }
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="mb-3.5 mt-0 text-base font-semibold">{t("settings_section_external_integration")}</h3>

<div id="field-external-search-engine" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_external_search_engine")}</span>
  <div class="inline-flex w-fit flex-wrap overflow-hidden rounded-md border border-border">
    {#each SEARCH_ENGINE_PRESETS as p (p.url)}
      <button
        type="button"
        class={searchEngineUrl === p.url
          ? "border-r border-border bg-primary px-3.5 py-1.5 text-sm text-primary-foreground last:border-r-0"
          : "border-r border-border bg-muted px-3.5 py-1.5 text-sm text-foreground last:border-r-0"}
        onclick={() => (searchEngineUrl = p.url)}
      >
        {p.label}
      </button>
    {/each}
  </div>
  <input
    type="text"
    class="mt-1.5 w-full rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground"
    placeholder={t("settings_external_search_template_placeholder")}
    bind:value={searchEngineUrl}
  />
  <p class="mb-4 mt-0 text-xs text-muted-foreground">
    {t("settings_external_search_help_before")}<code class="mfm-code">{"{query}"}</code>{t("settings_external_search_help_after")}
    <code class="mfm-code">http</code>{t("settings_external_search_help_or")}<code class="mfm-code">https</code>{t("settings_external_search_help_rest")}
  </p>
</div>

<div id="field-external-url-preview" class="mb-3 flex flex-col gap-1.5 text-sm">
  <label class="flex items-center gap-2"
    ><input type="checkbox" bind:checked={urlPreviewEnabled} /> {t("settings_external_url_preview")}</label
  >
  <span class="text-muted-foreground">{t("settings_external_summaly_proxy")}</span>
  <input
    type="text"
    class="w-full rounded-md border border-border bg-muted px-[9px] py-[7px] font-[inherit] text-foreground"
    placeholder={t("settings_external_summaly_proxy_placeholder")}
    bind:value={summalyProxyUrl}
  />
  <p class="mb-0 mt-0 text-xs text-muted-foreground">
    {t("settings_external_summaly_proxy_help")}
  </p>
  {#if summalyImported}
    <p class="mb-0 mt-0 text-xs text-destructive" data-testid="summaly-imported-notice">
      {t("settings_external_summaly_proxy_imported")}
    </p>
  {/if}
</div>

<div id="field-external-translate-engine" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_external_translate_engine")}</span>
  <div class="w-48">
    <Dropdown bind:value={translateEngine} options={TRANSLATE_ENGINE_OPTIONS} testid="translate-engine" />
  </div>
  {#if translateEngine === "local"}
    <LocalModelCard />
  {/if}
</div>

<div id="field-external-translate-lang" class="mb-3 flex flex-col gap-1.5 text-sm">
  <span class="text-muted-foreground">{t("settings_external_translate_lang")}</span>
  <!-- OSネイティブの<select>は一覧をWebKitGTK/OSが描画してテーマが効かないため、Dropdownを使う。 -->
  <div class="w-48">
    <Dropdown bind:value={translateTargetLang} options={translateLangOptions} testid="translate-target-lang" />
  </div>
  {#if translateEngine === "local"}
    <p class="mb-0 mt-0 text-xs text-muted-foreground">
      {t("settings_external_translate_local_help")}
    </p>
    {#if !langSupported}
      <p class="mb-0 mt-0 text-xs text-destructive" data-testid="translate-lang-unsupported">
        {t("settings_external_translate_lang_unsupported")}
      </p>
    {/if}
  {:else}
    <p class="mb-0 mt-0 text-xs text-muted-foreground">
      {t("settings_external_translate_server_help")}
    </p>
  {/if}
</div>

<SaveBar {busy} {saved} {err} onsave={save} />
