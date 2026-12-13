<script lang="ts">
  import { t } from "../lib/i18n";
  import { onMount } from "svelte";
  import { app } from "../lib/store.svelte";
  import { reauthMessage } from "../lib/reauthMessage";
  import { X } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import SettingsImport from "./settings/SettingsImport.svelte";
  import LicensesDialog from "./settings/LicensesDialog.svelte";

  // onclose があれば「戻る」導線を出す（ログイン済みで設定経由で開いた場合）。
  // 初回（アカウント0件）は onclose 未指定で戻る先が無いため非表示。
  // reauthAccount があれば host入力を省略し、そのアカウントの再認証フローになる。
  let {
    onclose,
    reauthAccount,
    reloadAfterImport,
  }: {
    onclose?: () => void;
    reauthAccount?: { id: string; host: string; username: string };
    // 設定インポート後の読み込み直し。未指定ならWebView全体をリロードする。テスト用。
    reloadAfterImport?: () => void;
  } = $props();

  // reauthAccount は再認証フロー開始時に設定され、その後の変更は想定していない。初期値参照でよい。
  // svelte-ignore state_referenced_locally
  let host = $state(reauthAccount?.host ?? "");
  let sessionId = $state<string | null>(null);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let importErr = $state<string | null>(null);
  let showLicenses = $state(false);

  onMount(() => {
    if (reauthAccount) void start();
  });

  async function start() {
    err = null;
    busy = true;
    try {
      sessionId = await app.addAccount(host.trim());
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }

  async function complete() {
    if (!sessionId) return;
    err = null;
    busy = true;
    try {
      await app.completeAccount(sessionId);
      sessionId = null;
      host = "";
      onclose?.(); // 完了できたらカラム表示/設定へ戻る
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="mx-auto my-12 max-w-[420px] rounded-xl border border-border bg-background p-6">
  <div class="mb-2 flex items-center justify-between">
    <h2 class="m-0 text-lg">
      {reauthAccount
        ? t("account_reauth_title", { username: reauthAccount.username, host: reauthAccount.host })
        : t("common_account_add")}
    </h2>
    {#if onclose}
      <Button type="button" variant="ghost" size="icon-xs" onclick={onclose} title={t("common_back")}><X size={16} /></Button>
    {/if}
  </div>
  {#if reauthAccount && !sessionId}
    <p class="mb-3.5 text-sm text-muted-foreground">
      {busy ? t("account_opening_auth") : t("account_open_auth_failed")}
    </p>
    {#if !busy}
      <Button
        type="button"
        variant="ghost"
        size="sm"
        class="text-muted-foreground hover:text-muted-foreground"
        onclick={start}>{t("account_retry")}</Button
      >
    {/if}
  {:else if !sessionId}
    <p class="mb-3.5 text-sm text-muted-foreground">
      {t("account_host_prompt")}
    </p>
    <div class="flex gap-2">
      <input
        class="flex-1 rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
        placeholder="misskey.example"
        bind:value={host}
        data-testid="add-account-host-input"
        onkeydown={(e) => e.key === "Enter" && host.trim() && start()}
      />
      <Button type="button" variant="default" size="default" disabled={busy || !host.trim()} onclick={start} data-testid="add-account-start">
        {busy ? "…" : t("account_open_auth")}
      </Button>
    </div>
  {:else}
    <p class="mb-3.5 text-sm text-muted-foreground">
      {reauthAccount
        ? reauthMessage(app.needsLogin.has(reauthAccount.id))
        : t("account_auth_instruction")}
    </p>
    <Button type="button" variant="default" size="default" class="mt-1.5" disabled={busy} onclick={complete} data-testid="add-account-complete">
      {busy ? t("account_checking") : t("account_auth_done")}
    </Button>
    <Button
      type="button"
      variant="ghost"
      size="sm"
      class="ml-2 text-muted-foreground hover:text-muted-foreground"
      onclick={() => (reauthAccount ? start() : (sessionId = null))}
    >
      {t("account_restart")}
    </Button>
  {/if}
  {#if err}<p class="mt-3 text-sm break-words text-destructive">{err}</p>{/if}
  <!-- 新規インストール(アカウント0件)では設定タブに辿り着けないため、ここから設定を取り込めるようにする。 -->
  {#if !reauthAccount && app.accounts.length === 0}
    <div class="mt-5 border-t border-border pt-4">
      <p class="mb-2 mt-0 text-sm text-muted-foreground">{t("account_migrate_heading")}</p>
      <div class="flex flex-wrap gap-2">
        <SettingsImport reload={reloadAfterImport} onerror={(m) => (importErr = m)} />
      </div>
      {#if importErr}
        <p class="mb-0 mt-3 text-sm break-words text-destructive" data-testid="add-account-import-error">{importErr}</p>
      {/if}
    </div>
  {/if}
  <!-- 設定(About)はアカウントがないと開けないため、ログイン前はここからライセンスの通知を開く(Issue #747)。 -->
  {#if app.accounts.length === 0}
    <button type="button" class="mt-4 border-0 bg-transparent p-0 text-sm text-primary hover:underline" onclick={() => (showLicenses = true)}>{t("common_oss_licenses")}</button>
    {#if showLicenses}<LicensesDialog onclose={() => (showLicenses = false)} />{/if}
  {/if}
</div>
