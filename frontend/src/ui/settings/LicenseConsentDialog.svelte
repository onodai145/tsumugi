<script lang="ts">
  import { t } from "../../lib/i18n";
  import { Button } from "$lib/components/ui/button";
  import { app } from "../../lib/store.svelte";
  import { pushModalHistory } from "../../lib/modalHistory";
  import { escapeOnLostFocus } from "../../lib/escapeOnLostFocus";
  import { formatBytes } from "../../lib/localModel";

  // PLaMo Community License への同意ダイアログ(Issue #603)。強制は Rust 側(start_local_model_download が版を検証する)で、
  // ここは同意を取る画面。ConfirmDialog と同じく portal で body 直下に置き、キャンセルに初期フォーカスする。
  let {
    sizeBytes,
    busy = false,
    networkWarning = null,
    onAccept,
    onCancel,
    onOpenLicense,
  }: {
    sizeBytes: number;
    busy?: boolean;
    // 回線の状態からの警告（モバイル通信・従量制・判定できないとき）。無ければ出さない。
    networkWarning?: string | null;
    onAccept: () => void;
    onCancel: () => void;
    onOpenLicense: () => void;
  } = $props();

  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  // 開いた時にキャンセルへフォーカスする(Enter 一発で同意にならない)。
  let cancelButton = $state<HTMLButtonElement | null>(null);
  $effect(() => {
    cancelButton?.focus();
  });

  // モバイルUIでは戻るボタンで、このダイアログだけを閉じる(ConfirmDialog と同じ)。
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
    class="w-[min(420px,92vw)] rounded-xl border border-border bg-background p-4"
    onclick={(e) => e.stopPropagation()}
    use:escapeOnLostFocus={() => onCancel()}
    role="dialog"
    aria-modal="true"
    aria-labelledby="license-dialog-title"
    tabindex="-1"
    data-testid="license-dialog"
  >
    <header id="license-dialog-title" class="mb-2.5 font-semibold">{t("settings_license_consent_title")}</header>
    <p class="mb-2 mt-0 text-sm text-foreground">
      {t("settings_license_consent_intro")}
    </p>
    <ul class="mb-2 mt-0 list-disc pl-5 text-sm text-foreground">
      <li>{t("settings_license_consent_free")}</li>
      <li>{t("settings_license_consent_redistribute")}</li>
      <li>{t("settings_license_consent_updates")}</li>
      <li>{t("settings_license_consent_size", { size: formatBytes(sizeBytes) })}</li>
    </ul>
    {#if networkWarning}
      <p class="mb-2 mt-0 rounded-lg bg-muted p-2 text-sm text-foreground" role="status" data-testid="license-network-warning">{networkWarning}</p>
    {/if}
    <p class="mb-4 mt-0 text-sm">
      <button type="button" class="border-0 bg-transparent p-0 text-left text-sm text-primary hover:underline" onclick={onOpenLicense}>
        {t("settings_license_consent_open_full")}
      </button>
    </p>
    <div class="flex justify-end gap-2">
      <Button bind:ref={cancelButton} variant="secondary" size="sm" onclick={onCancel} data-testid="license-cancel">{t("common_cancel")}</Button>
      <Button size="sm" onclick={onAccept} disabled={busy} data-testid="license-accept">{t("settings_license_consent_agree")}</Button>
    </div>
  </div>
</div>
