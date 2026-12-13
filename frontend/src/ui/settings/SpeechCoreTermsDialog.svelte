<script lang="ts">
  import { t } from "../../lib/i18n";
  import { Button } from "$lib/components/ui/button";
  import { app } from "../../lib/store.svelte";
  import { pushModalHistory } from "../../lib/modalHistory";
  import { escapeOnLostFocus } from "../../lib/escapeOnLostFocus";
  import { formatBytes } from "../../lib/localModel";
  import type { SpeechCoreTerms } from "../../lib/ipc";

  // VOICEVOX の利用規約(音声モデル・ONNX Runtime)への同意ダイアログ(Issue #625 段階2)。強制は Rust 側
  // (start_speech_core_download が版を検証する)で、ここは同意を取る画面。
  let {
    terms,
    sizeBytes,
    busy = false,
    onAccept,
    onCancel,
  }: {
    terms: SpeechCoreTerms;
    sizeBytes: number;
    busy?: boolean;
    onAccept: () => void;
    onCancel: () => void;
  } = $props();

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  // 開いた時に取りやめへフォーカスする(Enter 一発で同意にならない)。
  let cancelButton = $state<HTMLButtonElement | null>(null);
  $effect(() => {
    cancelButton?.focus();
  });

  // モバイルUIでは戻るボタンで、このダイアログだけを閉じる(LicenseConsentDialog と同じ)。
  $effect(() => {
    if (!app.useMobileUi()) return;
    return pushModalHistory(() => onCancel());
  });
</script>

<div
  class="fixed inset-0 grid items-start justify-items-center bg-black/45 pt-[max(8vh,var(--safe-top))]"
  style="z-index:1000"
  use:portal
  onclick={onCancel}
  onkeydown={(e) => e.key === "Escape" && onCancel()}
  role="presentation"
>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="w-[min(560px,92vw)] rounded-xl border border-border bg-background p-4"
    onclick={(e) => e.stopPropagation()}
    use:escapeOnLostFocus={() => onCancel()}
    role="dialog"
    aria-modal="true"
    aria-labelledby="speech-terms-title"
    tabindex="-1"
    data-testid="speech-terms-dialog"
  >
    <header id="speech-terms-title" class="mb-2.5 font-semibold">{t("settings_speech_terms_title")}</header>
    <p class="mb-2 mt-0 text-sm text-foreground">
      {t("settings_speech_terms_intro")}
    </p>
    <p class="mb-2 mt-0 text-sm text-foreground">{t("settings_speech_terms_size", { size: formatBytes(sizeBytes) })}</p>
    <div class="mb-3 max-h-[40vh] overflow-auto rounded-lg border border-border bg-muted p-2.5">
      <pre class="m-0 whitespace-pre-wrap break-words font-[inherit] text-xs text-foreground" data-testid="speech-terms-text">{terms.voiceModels}

{terms.onnxruntime}</pre>
    </div>
    <div class="flex justify-end gap-2">
      <Button bind:ref={cancelButton} variant="secondary" size="sm" onclick={onCancel} data-testid="speech-terms-cancel">{t("common_cancel")}</Button>
      <Button size="sm" onclick={onAccept} disabled={busy} data-testid="speech-terms-accept">{t("settings_speech_terms_agree")}</Button>
    </div>
  </div>
</div>
