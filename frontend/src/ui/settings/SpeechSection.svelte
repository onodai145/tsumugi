<script lang="ts">
  import { t } from "../../lib/i18n";
  import { SPEECH_TRY_TEXT } from "../../lib/speechText";
  import { onMount } from "svelte";
  import SaveBar from "./SaveBar.svelte";
  import { Button } from "$lib/components/ui/button";
  import { app } from "../../lib/store.svelte";
  import { commands, unwrap, type SpeechCoreInfo, type SpeechEngineKind, type Voice } from "../../lib/ipc";
  import { isLinuxPlatform, isMobilePlatform } from "../../lib/platform";
  import { isVoiceOfEngine, voiceIdForEngine } from "../../lib/speechDefaults";
  import { creditFor, installedVoices } from "../../lib/speechCore";
  import { uiMessageText } from "../../lib/uiMessage";
  import SpeechCoreSection from "./SpeechCoreSection.svelte";
  import Dropdown from "../Dropdown.svelte";

  // 読み上げの全体設定(Issue #625)。外部の VOICEVOX 互換エンジン(VOICEVOX ENGINE / AivisSpeech Engine)に接続するか、
  // 内蔵の VOICEVOX CORE(段階2。デスクトップのみ)、OS 標準の音声合成(Issue #837)を使う。
  let enabled = $state(app.speech.enabled);
  let engine = $state<SpeechEngineKind>(app.speech.engine);
  /// 内蔵エンジンの状態(`SpeechCoreSection` が埋める)。取得済みの声の選択肢とクレジットに使う。
  let coreInfo = $state<SpeechCoreInfo | null>(null);
  /// この環境が内蔵エンジンに対応しているか。外部エンジンを選んでいる間は `SpeechCoreSection` が無いので、マウント時に引く。
  let coreSupportedAtMount = $state(true);
  const coreUnsupported = $derived(!coreSupportedAtMount || coreInfo?.supported === false);

  onMount(() => {
    commands
      .getSpeechCoreInfo()
      .then((r) => {
        if (r.status === "ok" && r.data && r.data.supported === false) coreSupportedAtMount = false;
      })
      .catch(() => {});
  });
  let externalUrl = $state(app.speech.externalUrl);
  let defaultVoiceId = $state(app.speech.defaultVoiceId);
  let speedScale = $state(app.speech.speedScale);
  let volume = $state(app.speech.volume);

  let voices = $state<Voice[]>([]);
  /// OS 標準の声(OS 標準を選んでいる間に取得する)。
  let osVoices = $state<Voice[]>([]);
  let osVoicesError = $state<string | null>(null);
  let connecting = $state(false);
  let connectResult = $state<string | null>(null);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let saved = $state(false);
  let actionErr = $state<string | null>(null);

  /// 失敗の理由(`unwrap` が投げる `AppError` や、ストアが投げる `Error` の message)。
  function reason(e: unknown): string {
    return e instanceof Error ? e.message : String(e);
  }

  const statusText = $derived.by(() => {
    const s = app.speechStatus;
    // 状態は、保存済みのエンジンのもの。保存前にラジオを切り替えただけなら、出さない(別のエンジンの状態になる)。
    if (engine !== app.speech.engine) return "";
    if (engine === "voicevoxCore" || engine === "os") {
      if (s.type === "ok") return engine === "os" ? t("settings_speech_os_working") : t("settings_speech_core_working");
      if (s.type === "error") return t("settings_speech_failing", { message: uiMessageText(s.message) });
      return "";
    }
    if (s.type === "ok") return t("settings_speech_engine_connected");
    if (s.type === "error") return t("settings_speech_engine_unreachable", { message: uiMessageText(s.message) });
    return "";
  });
  /// 声の選択肢。外部は接続テストで取得したもの、内蔵は取得済みの VVM の声、OS 標準は「OS の既定の声」と端末の声。
  const voiceOptions = $derived(
    engine === "os"
      ? [{ id: "", label: t("settings_speech_os_default_voice") }, ...osVoices]
      : engine === "voicevoxCore"
        ? installedVoices(coreInfo)
        : voices,
  );

  /// エンジンを切り替えたときだけ、声の指定を新しいエンジンのものにする。
  function switchEngine(next: SpeechEngineKind) {
    defaultVoiceId = voiceIdForEngine(next, defaultVoiceId, app.speech.defaultVoiceId);
  }

  // OS 標準を選んでいる間は、端末の声を取得する。無くなった声の指定は、OS の既定に戻す。
  $effect(() => {
    if (engine !== "os") return;
    let cancelled = false;
    osVoicesError = null;
    unwrap(commands.listOsSpeechVoices())
      .then((list) => {
        if (cancelled) return;
        osVoices = list;
        if (isVoiceOfEngine("os", defaultVoiceId) && !list.some((v) => v.id === defaultVoiceId)) defaultVoiceId = "";
      })
      .catch((e) => {
        if (!cancelled) osVoicesError = reason(e);
      });
    return () => {
      cancelled = true;
    };
  });
  // 内蔵に切り替えたとき、いまの声の ID(外部エンジンのもの)が取得済みの声に無ければ、取得済みの声の先頭にする。
  $effect(() => {
    if (engine !== "voicevoxCore" || !coreInfo) return;
    const options = installedVoices(coreInfo);
    if (options.length > 0 && !options.some((v) => v.id === defaultVoiceId)) defaultVoiceId = options[0].id;
  });
  const credit = $derived(engine === "voicevoxCore" ? creditFor(coreInfo, defaultVoiceId) : null);

  /// 入力欄の URL(未保存でよい)でエンジンに接続し、選べる声を取得する。
  async function connectTest() {
    connectResult = null;
    connecting = true;
    try {
      voices = await unwrap(commands.listSpeechVoices(externalUrl.trim()));
      connectResult = t("settings_speech_connected_voices", { count: voices.length });
      if (!voices.some((v) => v.id === defaultVoiceId)) defaultVoiceId = voices[0]?.id ?? "";
    } catch (e) {
      voices = [];
      connectResult = t("settings_speech_connect_failed", { message: reason(e) });
    } finally {
      connecting = false;
    }
  }

  async function save() {
    err = null;
    saved = false;
    busy = true;
    try {
      await app.setSpeechSettings({
        enabled,
        engine,
        externalUrl: externalUrl.trim(),
        defaultVoiceId,
        speedScale: Number(speedScale),
        volume: Number(volume),
      });
      // Rust が整えた値(末尾のスラッシュ除去など)を入力欄に戻す。
      externalUrl = app.speech.externalUrl;
      saved = true;
    } catch (e) {
      err = reason(e);
    } finally {
      busy = false;
    }
  }

  /// 保存済みの設定で、固定の文を読み上げる。
  async function trySpeak() {
    actionErr = null;
    try {
      await unwrap(commands.testSpeech(SPEECH_TRY_TEXT));
    } catch (e) {
      actionErr = reason(e);
    }
  }

  async function stop() {
    actionErr = null;
    try {
      await unwrap(commands.stopSpeech());
    } catch (e) {
      actionErr = reason(e);
    }
  }

  const inputClass = "rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground";
</script>

<h3 class="mb-3.5 mt-0 text-base font-semibold">{t("settings_section_speech")}</h3>

<label id="field-speech-enabled" class="mb-2 flex items-center gap-2 text-sm">
  <input type="checkbox" data-testid="speech-enabled" bind:checked={enabled} /> {t("settings_speech_enabled")}
</label>
<p class="my-1 mb-4 text-xs text-muted-foreground">
  {t("settings_speech_enabled_help")}
</p>

<fieldset id="field-speech-engine" class="mb-3 mt-0 flex flex-wrap gap-x-4 gap-y-1 border-0 p-0 text-sm">
  <legend class="mb-1 text-muted-foreground">{t("settings_speech_engine")}</legend>
  <label class="flex items-center gap-1.5">
    <input type="radio" name="speech-engine" value="external" data-testid="speech-engine-external" bind:group={engine} onchange={() => switchEngine("external")} /> {t("settings_speech_engine_external")}
  </label>
  <label class="flex items-center gap-1.5">
    <input type="radio" name="speech-engine" value="voicevoxCore" data-testid="speech-engine-core" bind:group={engine} disabled={coreUnsupported} onchange={() => switchEngine("voicevoxCore")} /> {t("settings_speech_engine_core")}{coreUnsupported ? t("settings_speech_engine_unavailable") : ""}
  </label>
  <label class="flex items-center gap-1.5">
    <input type="radio" name="speech-engine" value="os" data-testid="speech-engine-os" bind:group={engine} onchange={() => switchEngine("os")} /> {t("settings_speech_engine_os")}
  </label>
</fieldset>

{#if engine === "external"}
  <label class="mb-2 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("settings_speech_engine_url")}</span>
    <input class={inputClass} data-testid="speech-url" placeholder="http://192.168.1.10:50021" bind:value={externalUrl} />
  </label>
  <div class="mb-2 flex items-center gap-2 text-sm">
    <Button variant="outline" disabled={connecting || !externalUrl.trim()} onclick={connectTest} data-testid="speech-connect-test">
      {connecting ? t("settings_speech_connecting") : t("settings_speech_connect_test")}
    </Button>
    {#if connectResult}<span class="break-words text-xs text-muted-foreground" data-testid="speech-connect-result">{connectResult}</span>{/if}
  </div>
{:else if engine === "voicevoxCore"}
  <SpeechCoreSection bind:info={coreInfo} />
{/if}
{#if statusText}
  <p class="my-1 mb-3 text-xs {app.speechStatus.type === 'error' ? 'text-destructive' : 'text-muted-foreground'}" data-testid="speech-status">{statusText}</p>
{/if}
{#if engine === "external"}
  <p class="my-1 mb-4 text-xs text-muted-foreground">
    {t("settings_speech_engine_external_help")}
    {#if isMobilePlatform}
      {t("settings_speech_android_http_help")}
    {/if}
  </p>
{:else if engine === "os"}
  <p class="my-1 mb-4 text-xs text-muted-foreground">
    {t("settings_speech_os_help")}
    {#if isLinuxPlatform}
      {t("settings_speech_os_linux_help")}
    {/if}
  </p>
{/if}

<div id="field-speech-voice" class="mb-2 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_speech_default_voice")}</span>
  <!-- OSネイティブの<select>は一覧をWebKitGTK/OSが描画してテーマが効かないため、Dropdownを使う(スタイルガイド)。 -->
  <Dropdown
    bind:value={defaultVoiceId}
    options={voiceOptions.map((v) => ({ value: v.id, label: v.label }))}
    placeholder={defaultVoiceId ? t("settings_speech_current_voice", { voice: defaultVoiceId }) : engine === "voicevoxCore" ? t("settings_speech_fetch_voices") : t("settings_speech_fetch_voices_by_test")}
    testid="speech-voice"
  />
</div>
{#if engine === "os" && osVoicesError}
  <p class="my-1 mb-3 break-words text-xs text-destructive" data-testid="speech-os-voices-error">{t("settings_speech_os_voices_failed", { message: osVoicesError })}</p>
{/if}
{#if credit}
  <p class="my-1 mb-3 text-xs text-muted-foreground" data-testid="speech-core-credit">{t("settings_speech_credit", { credit })}</p>
{/if}

<label id="field-speech-speed" class="mb-2 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_speech_speed_value", { value: speedScale })}</span>
  <input type="range" min="0.5" max="2" step="0.1" data-testid="speech-speed" bind:value={speedScale} />
</label>
<label id="field-speech-volume" class="mb-3 flex flex-col gap-1 text-sm">
  <span class="text-muted-foreground">{t("settings_speech_volume_value", { value: volume })}</span>
  <input type="range" min="0.1" max="2" step="0.1" data-testid="speech-volume" bind:value={volume} />
</label>

<div id="field-speech-try" class="mb-2 flex items-center gap-2 text-sm">
  <Button variant="outline" onclick={trySpeak} data-testid="speech-try">{t("settings_speech_try")}</Button>
  <Button variant="outline" onclick={stop} data-testid="speech-stop">{t("common_stop")}</Button>
  <span class="text-xs text-muted-foreground">{t("settings_speech_try_help")}</span>
</div>
{#if actionErr}<p class="my-1 break-words text-sm text-destructive">{actionErr}</p>{/if}

<p class="my-3 text-xs text-muted-foreground" data-testid="speech-credit">
  {t("settings_speech_credit_help")}
</p>

<SaveBar {busy} {saved} {err} onsave={save} />
