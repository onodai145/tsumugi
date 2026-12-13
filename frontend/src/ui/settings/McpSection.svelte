<script lang="ts">
  import { t } from "../../lib/i18n";
  import { onMount } from "svelte";
  import { app } from "../../lib/store.svelte";
  import { commands, type McpStatus, type UiMessage } from "../../lib/ipc";
  import { uiMessageText } from "../../lib/uiMessage";
  import { Button } from "$lib/components/ui/button";

  let status = $state<McpStatus | null>(null);
  let portInput = $state(49731);
  let token = $state<string | null>(null);
  let tokenVisible = $state(false);
  let confirmRegenerate = $state(false);
  let busy = $state(false);
  let err = $state<string | null>(null);
  let copied = $state<string | null>(null);

  const endpoint = $derived(`http://127.0.0.1:${status?.port ?? 49731}/mcp`);
  const stateLabel = $derived.by(() => {
    const s = status?.state;
    if (!s) return "";
    if (s.type === "running") return t("settings_mcp_running");
    if (s.type === "error") return t("settings_mcp_error", { message: uiMessageText(s.message) });
    return t("settings_mcp_stopped");
  });

  function apply(s: McpStatus) {
    status = s;
    portInput = s.port;
  }

  onMount(async () => {
    const s = await run(() => commands.getMcpStatus());
    if (s) apply(s);
  });

  async function run<T>(f: () => Promise<{ status: "ok"; data: T } | { status: "error"; error: UiMessage }>) {
    err = null;
    busy = true;
    try {
      const r = await f();
      if (r.status === "error") {
        err = uiMessageText(r.error);
        return null;
      }
      return r.data;
    } catch (e) {
      err = String(e);
      return null;
    } finally {
      busy = false;
    }
  }

  async function toggleEnabled(e: Event) {
    // await の後は e.currentTarget が null になるので、先に要素を持っておく。
    const el = e.currentTarget as HTMLInputElement;
    const s = await run(() => commands.setMcpEnabled(el.checked));
    if (s) apply(s);
    else el.checked = status?.enabled ?? false; // 失敗したら、表示を保存済みの状態に戻す
  }

  /// バインド失敗(ポート使用中など)のあと、同じ設定でもう一度起動を試す。
  async function retry() {
    const s = await run(() => commands.setMcpEnabled(true));
    if (s) apply(s);
  }

  async function commitPort() {
    if (!status) return;
    // 空・小数・範囲外は、サーバーへ送る前に弾く(型変換エラーの英語メッセージを出さないため)。
    if (!Number.isInteger(portInput) || portInput < 1024 || portInput > 65535) {
      err = t("settings_mcp_port_invalid");
      portInput = status.port;
      return;
    }
    if (portInput === status.port) return;
    const s = await run(() => commands.setMcpPort(portInput));
    if (s) apply(s);
    else portInput = status.port;
  }

  async function toggleAccount(e: Event, id: string) {
    const el = e.currentTarget as HTMLInputElement;
    const s = await run(() => commands.setMcpAccountExposed(id, el.checked));
    if (s) apply(s);
    else el.checked = status?.exposedAccountIds.includes(id) ?? false;
  }

  async function toggleToken() {
    if (tokenVisible) {
      tokenVisible = false;
      return;
    }
    if (token === null) {
      const t = await run(() => commands.getMcpToken());
      if (t === null) return;
      token = t;
    }
    tokenVisible = true;
  }

  async function regenerate() {
    const t = await run(() => commands.regenerateMcpToken());
    confirmRegenerate = false;
    if (t === null) return;
    token = t;
    tokenVisible = true;
  }

  async function copy(kind: string, text: string) {
    try {
      await navigator.clipboard.writeText(text);
      copied = kind;
      setTimeout(() => (copied = copied === kind ? null : copied), 1500);
    } catch {
      err = t("settings_mcp_copy_failed");
    }
  }

  async function ensureToken(): Promise<string | null> {
    if (token === null) {
      const t = await run(() => commands.getMcpToken());
      if (t === null) return null;
      token = t;
    }
    return token;
  }

  async function copyToken() {
    const t = await ensureToken();
    if (t !== null) await copy("token", t);
  }

  async function copySnippet() {
    const t = await ensureToken();
    if (t === null) return;
    await copy("snippet", `claude mcp add --transport http tsumugi ${endpoint} --header "Authorization: Bearer ${t}"`);
  }
</script>

<h3 class="mb-2 mt-0 text-base font-semibold">{t("settings_section_mcp")}</h3>
<p class="mb-3.5 mt-0 text-sm text-muted-foreground">
  {t("settings_mcp_help")}
</p>
<p data-testid="mcp-warning" class="mb-3.5 mt-0 rounded-lg border border-border bg-muted px-2.5 py-2 text-sm">
  {t("settings_mcp_warning")}
</p>

{#if err}
  <p data-testid="mcp-error" class="mb-3 mt-0 text-sm text-destructive">{err}</p>
{/if}

{#if status}
  <label id="field-mcp-enabled" class="mb-2 flex items-center gap-2 text-sm">
    <input
      type="checkbox"
      data-testid="mcp-enabled"
      checked={status.enabled}
      disabled={busy}
      onchange={toggleEnabled}
    />
    {t("settings_mcp_enable")}
  </label>
  <p data-testid="mcp-state" class="mb-3 mt-0 flex items-center gap-2 text-xs text-muted-foreground">
    <span>{stateLabel}</span>
    {#if status.enabled && status.state.type === "error"}
      <Button variant="outline" size="xs" data-testid="mcp-retry" disabled={busy} onclick={retry}>{t("common_retry")}</Button>
    {/if}
  </p>

  <div id="field-mcp-accounts" class="mb-3.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("settings_mcp_accounts")}</span>
    {#each app.accounts as a (a.id)}
      <label class="flex items-center gap-2">
        <input
          type="checkbox"
          data-testid={`mcp-account-${a.id}`}
          checked={status.exposedAccountIds.includes(a.id)}
          disabled={busy}
          onchange={(e) => toggleAccount(e, a.id)}
        />
        {a.displayName}(@{a.username}@{a.host})
      </label>
    {/each}
  </div>

  <label id="field-mcp-port" class="mb-3.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("settings_mcp_port")}</span>
    <input
      class="w-32 rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground"
      type="number"
      min="1024"
      max="65535"
      data-testid="mcp-port"
      bind:value={portInput}
      onchange={commitPort}
    />
  </label>

  <div id="field-mcp-endpoint" class="mb-3.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("settings_mcp_endpoint")}</span>
    <div class="flex items-center gap-2">
      <code data-testid="mcp-endpoint" class="rounded-lg border border-border bg-muted px-2.5 py-2">{endpoint}</code>
      <Button variant="outline" size="sm" onclick={() => copy("endpoint", endpoint)}>
        {copied === "endpoint" ? t("common_copied") : t("common_copy")}
      </Button>
    </div>
  </div>

  <div id="field-mcp-token" class="mb-3.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("settings_mcp_token")}</span>
    <div class="flex flex-wrap items-center gap-2">
      <code data-testid="mcp-token" class="rounded-lg border border-border bg-muted px-2.5 py-2">
        {tokenVisible && token !== null ? token : "••••••••••••••••••••"}
      </code>
      <Button variant="outline" size="sm" data-testid="mcp-token-toggle" onclick={toggleToken}>
        {tokenVisible ? t("settings_mcp_token_hide") : t("settings_mcp_token_show")}
      </Button>
      <Button variant="outline" size="sm" data-testid="mcp-token-copy" onclick={copyToken}>
        {copied === "token" ? t("common_copied") : t("common_copy")}
      </Button>
      {#if !confirmRegenerate}
        <Button variant="outline" size="sm" data-testid="mcp-regenerate" onclick={() => (confirmRegenerate = true)}>
          {t("settings_mcp_token_regenerate")}
        </Button>
      {:else}
        <span class="text-xs text-muted-foreground">{t("settings_mcp_token_regenerate_help")}</span>
        <Button variant="destructive" size="sm" data-testid="mcp-regenerate-confirm" onclick={regenerate}>
          {t("settings_mcp_token_regenerate_confirm")}
        </Button>
        <Button variant="outline" size="sm" onclick={() => (confirmRegenerate = false)}>{t("common_cancel")}</Button>
      {/if}
    </div>
  </div>

  <div id="field-mcp-snippet" class="mb-3.5 flex flex-col gap-1 text-sm">
    <span class="text-muted-foreground">{t("settings_mcp_snippet")}</span>
    <div>
      <Button variant="outline" size="sm" data-testid="mcp-snippet-copy" onclick={copySnippet}>
        {copied === "snippet" ? t("common_copied") : t("settings_mcp_snippet_copy")}
      </Button>
    </div>
  </div>
{/if}
