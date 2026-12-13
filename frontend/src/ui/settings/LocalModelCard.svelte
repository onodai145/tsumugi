<script lang="ts">
  import { t } from "../../lib/i18n";
  import { onMount } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { Button } from "$lib/components/ui/button";
  import { commands, events, unwrap } from "../../lib/ipc";
  import type { LocalModelInfo, LocalModelStatus } from "../../lib/ipc";
  import { downloadWarning, formatBytes, progressPercent, statusText, UNKNOWN_NETWORK } from "../../lib/localModel";
  import ConfirmDialog from "../ConfirmDialog.svelte";
  import LicenseConsentDialog from "./LicenseConsentDialog.svelte";

  // ローカル翻訳(PLaMo 3 Translate)のモデルの状態・ダウンロード・削除(Issue #603)。
  // 状態はマウント時に Rust から取り、変化は Event で受ける。設定画面を閉じてもダウンロードは続くので、
  // 開き直したときは現在の進捗がそのまま見える。
  let info = $state<LocalModelInfo | null>(null);
  let status = $state<LocalModelStatus>({ type: "notInstalled" });
  let err = $state<string | null>(null);
  let consentOpen = $state(false);
  let confirmOpen = $state(false);
  // ダウンロード前の確認の文面（モバイル通信・従量制・回線が判定できないとき）。無ければ null。確認と同意の両方のダイアログが使う。
  let networkWarning = $state<string | null>(null);
  // 回線の状態を読んでいる間 true（連打で二重に確認を出さない）。
  let checking = $state(false);
  let deleteOpen = $state(false);

  // イベントを受けるたびに進める。refresh の応答が、それより新しいイベントの状態を古いスナップショットで上書きしないために使う。
  let eventSeq = 0;

  // `infoOnly` のときは status に触れない（イベントが運んだ状態を、スナップショットで上書きしない）。
  async function refresh(infoOnly = false) {
    const seqAtRequest = eventSeq;
    const i = await unwrap(commands.getLocalModelStatus());
    info = i;
    // 応答を待つ間にイベントが届いていたら、そちらが新しい。info（同意済みなど）だけ更新する。
    if (!infoOnly && eventSeq === seqAtRequest) status = i.status;
  }

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void (async () => {
      // 状態の取得より先にイベントを購読する。取得してから購読すると、その間に届いた終了イベント
      // （検証中→取得済み、ダウンロード中→失敗）を取りこぼし、以後イベントは来ないので表示が固まる。
      try {
        const u = await events.localModelStatusChanged.listen((e) => {
          eventSeq++;
          status = e.payload.status;
          // 止まった状態では、再開できる途中のファイルの有無（partialBytes）が変わっているので、取り直す。
          if (status.type === "notInstalled" || status.type === "failed" || status.type === "ready") {
            refresh(true).catch((e) => (err = String(e)));
          }
        });
        if (disposed) u();
        else unlisten = u;
      } catch (e) {
        err = String(e);
      }
      if (disposed) return;
      try {
        await refresh();
      } catch (e) {
        err = String(e);
      }
    })();
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  // 開始を要求してから応答が返るまで true。連打で2回目を送って、Rust の「すでにダウンロード中です」を赤字で出さないため。
  let starting = $state(false);

  async function start() {
    if (starting || !info) return;
    err = null;
    starting = true;
    try {
      await unwrap(commands.startLocalModelDownload(info.licenseVersion));
      consentOpen = false;
      confirmOpen = false;
      await refresh();
    } catch (e) {
      consentOpen = false;
      confirmOpen = false;
      err = String(e);
    } finally {
      starting = false;
    }
  }

  // 回線の状態を読み、確認が要るとき（モバイル通信・従量制・判定できないとき）か、同意が要るときだけダイアログを出す。
  // 状態を取得できなくても、不明として確認を出すだけで、続ければ開始できる。
  // 同意済みの版が現行と同じで、確認も要らないなら、ダイアログを出さずに開始する(版が変わったときだけ再同意)。
  async function onDownload() {
    if (!info || starting || checking) return;
    checking = true;
    let warning: string | null;
    try {
      warning = downloadWarning(await commands.getNetworkStatus(), info.sizeBytes);
    } catch {
      warning = downloadWarning(UNKNOWN_NETWORK, info.sizeBytes);
    } finally {
      checking = false;
    }
    networkWarning = warning;
    if (info.licenseAccepted && !warning) void start();
    else if (info.licenseAccepted) confirmOpen = true;
    else consentOpen = true;
  }

  async function cancel() {
    try {
      await unwrap(commands.cancelLocalModelDownload());
    } catch (e) {
      err = String(e);
    }
  }

  async function remove() {
    deleteOpen = false;
    err = null;
    try {
      await unwrap(commands.deleteLocalModel());
      await refresh();
    } catch (e) {
      err = String(e);
    }
  }
</script>

<div class="mt-1.5 rounded-lg border border-border p-3 text-sm" data-testid="local-model-card">
  {#if !info}
    <!-- 状態を読み込むまで、初期値の「未取得」やダウンロードボタンを出さない(進行中でも一瞬ボタンが見えてしまう)。 -->
    {#if err}
      <p class="m-0 text-xs text-destructive" role="alert">{err}</p>
    {:else}
      <p class="m-0 text-muted-foreground">{t("common_loading")}</p>
    {/if}
  {:else if !info.supported}
    <p class="m-0 text-muted-foreground">{t("settings_local_model_unsupported")}</p>
  {:else}
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-col gap-0.5">
        <span class="font-semibold">{t("settings_local_model_name")}</span>
        <span class="text-xs text-muted-foreground" data-testid="local-model-status">{statusText(status)}</span>
        <span class="text-xs text-muted-foreground">{t("settings_local_model_size", { size: formatBytes(info.sizeBytes) })}</span>
        {#if (status.type === "notInstalled" || status.type === "failed") && info.partialBytes > 0}
          <span class="text-xs text-muted-foreground">
            {t("settings_local_model_partial", { size: formatBytes(info.partialBytes) })}
          </span>
        {/if}
      </div>
      <div class="flex gap-2">
        {#if status.type === "notInstalled" || status.type === "failed"}
          <Button size="sm" onclick={onDownload} disabled={starting || checking} data-testid="local-model-download">{t("settings_local_model_download")}</Button>
        {:else if status.type === "downloading"}
          <Button size="sm" variant="secondary" onclick={cancel} data-testid="local-model-cancel">{t("common_cancel")}</Button>
        {:else if status.type === "ready"}
          <Button size="sm" variant="secondary" onclick={() => (deleteOpen = true)} data-testid="local-model-delete">{t("common_delete")}</Button>
        {/if}
      </div>
    </div>
    {#if status.type === "downloading"}
      <div
        class="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-muted"
        role="progressbar"
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow={progressPercent(status.downloaded, status.total)}
        data-testid="local-model-progress"
      >
        <div class="h-full bg-primary" style={`width:${progressPercent(status.downloaded, status.total)}%`}></div>
      </div>
    {/if}
    {#if err}
      <p class="mb-0 mt-2 text-xs text-destructive" role="alert">{err}</p>
    {/if}
    <p class="mb-0 mt-2 text-xs text-muted-foreground">
      Built with PLaMo ·
      <button
        type="button"
        class="border-0 bg-transparent p-0 text-xs text-primary hover:underline"
        onclick={() => info && openUrl(info.licenseUrl)}
      >
        PLaMo Community License
      </button>
    </p>
  {/if}
</div>

{#if confirmOpen && info}
  <ConfirmDialog
    title={t("settings_local_model_download_title")}
    message={networkWarning ?? ""}
    confirmLabel={t("settings_local_model_download")}
    onConfirm={start}
    onCancel={() => (confirmOpen = false)}
  />
{/if}
{#if consentOpen && info}
  <LicenseConsentDialog
    sizeBytes={info.sizeBytes}
    busy={starting}
    {networkWarning}
    onAccept={start}
    onCancel={() => (consentOpen = false)}
    onOpenLicense={() => info && openUrl(info.licenseUrl)}
  />
{/if}
{#if deleteOpen}
  <ConfirmDialog
    title={t("settings_local_model_delete_title")}
    message={t("settings_local_model_delete_message")}
    confirmLabel={t("common_delete")}
    danger
    onConfirm={remove}
    onCancel={() => (deleteOpen = false)}
  />
{/if}
