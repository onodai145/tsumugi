<script lang="ts">
  import { commands } from "../../bindings/tauri.gen";
  import type { CacheBackendConfig, DbTlsMode } from "../../bindings/tauri.gen";
  import { Button } from "$lib/components/ui/button";
  import { isMobilePlatform } from "../../lib/platform";
  import { DB_TLS_MODES, dbErrorLabel, isVerifyMode, withDbTlsDefaults } from "../../lib/dbTls";

  let mode = $state<CacheBackendConfig["type"]>("sqlite");
  let host = $state("");
  let port = $state(5432);
  let database = $state("");
  let user = $state("");
  let password = $state("");
  let tlsMode = $state<DbTlsMode>("prefer");
  let caPem = $state("");
  let loading = $state(true);
  let busy = $state(false);
  let err = $state<string | null>(null);
  // CA ファイルを読めなかった理由。接続の失敗(err)とは別に、ファイルの欄の下に出す。
  let caFileErr = $state<string | null>(null);
  let saved = $state(false);

  // Android(スマホ)は sqlx が OS の CA を読めないので、検証系のモードは PEM が必須(Rust も弾く)。
  const needsCa = $derived(
    isMobilePlatform && (mode === "postgres" || mode === "mySql") && isVerifyMode(tlsMode),
  );
  const missingCa = $derived(needsCa && caPem.trim() === "");

  const DEFAULT_PORTS = { postgres: 5432, mySql: 3306 } as const;
  // ポート番号の既定値をモードに合わせて切り替える(PostgreSQL: 5432, MySQL: 3306)。
  // ユーザーが既に値を入力済みの場合に上書きしないよう、既定値のいずれかと一致している
  // 場合だけ切り替える(手入力した値を消さないため)。
  function onModeChange(next: CacheBackendConfig["type"]) {
    if (next === "sqlite") return;
    if (port === 5432 || port === 3306) port = DEFAULT_PORTS[next];
  }

  $effect(() => {
    void commands.getCacheBackend().then((r) => {
      loading = false;
      if (r.status !== "ok") return;
      mode = r.data.type;
      if (r.data.type === "postgres" || r.data.type === "mySql") {
        host = r.data.host;
        port = r.data.port;
        database = r.data.database;
        user = r.data.user;
        const t = withDbTlsDefaults(r.data.tls);
        tlsMode = t.mode;
        caPem = t.caPem;
      }
    });
  });

  async function save() {
    err = null;
    saved = false;
    busy = true;
    try {
      let config: CacheBackendConfig;
      // 検証系のモードのときだけ CA を渡す(他のモードでは使わないので、入力欄に残っていても送らない)。
      const tls = {
        mode: tlsMode,
        caPem: isVerifyMode(tlsMode) && caPem.trim() !== "" ? caPem : null,
      };
      if (mode === "sqlite") {
        config = { type: "sqlite" };
      } else if (mode === "postgres") {
        config = { type: "postgres", host, port, database, user, tls };
      } else {
        config = { type: "mySql", host, port, database, user, tls };
      }
      const r = await commands.setCacheBackend(config, mode === "sqlite" ? null : password);
      if (r.status !== "ok") {
        err = r.error;
        return;
      }
      password = "";
      saved = true;
    } catch (e) {
      err = String(e);
    } finally {
      busy = false;
    }
  }

  // PEM をファイルから読み込む(ペーストの代わり。デスクトップ向け)。
  async function loadCaFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    caFileErr = null;
    try {
      caPem = await file.text();
    } catch (error) {
      caFileErr = `ファイルを読めませんでした: ${String(error)}`;
    } finally {
      input.value = "";
    }
  }
</script>

<h3 class="mb-2 mt-0 text-base font-semibold">ノートキャッシュのバックエンド</h3>
<p class="mb-3.5 mt-0 text-sm text-muted-foreground">
  切り替えは即座に反映されます(再起動不要)。接続に失敗した場合、切替前のバックエンドのまま維持されます。
</p>

{#if !loading}
  <label class="mb-2 flex items-center gap-2 text-sm">
    <input type="radio" bind:group={mode} value="sqlite" onchange={() => onModeChange("sqlite")} />
    SQLite(ローカル、既定)
  </label>
  <label class="mb-2 flex items-center gap-2 text-sm">
    <input type="radio" bind:group={mode} value="postgres" onchange={() => onModeChange("postgres")} />
    PostgreSQL
  </label>
  <label class="mb-2 flex items-center gap-2 text-sm">
    <input type="radio" bind:group={mode} value="mySql" onchange={() => onModeChange("mySql")} />
    MySQL / MariaDB
  </label>

  {#if mode === "postgres" || mode === "mySql"}
    <div class="mt-2 flex flex-col gap-2.5">
      <label class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">ホスト</span>
        <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="text" bind:value={host} />
      </label>
      <label class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">ポート</span>
        <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="number" min="1" max="65535" bind:value={port} />
      </label>
      <label class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">データベース名</span>
        <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="text" bind:value={database} />
      </label>
      <label class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">ユーザー名</span>
        <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="text" bind:value={user} />
      </label>
      <label class="flex flex-col gap-1 text-sm">
        <span class="text-muted-foreground">パスワード</span>
        <input class="rounded-lg border border-border bg-muted px-2.5 py-2 font-[inherit] text-foreground" type="password" bind:value={password} />
      </label>
      <fieldset class="mt-1 flex flex-col gap-1.5 border-0 p-0">
        <legend class="mb-1 p-0 text-sm text-muted-foreground">TLS</legend>
        {#each DB_TLS_MODES as m (m.value)}
          <label class="flex items-start gap-2 text-sm">
            <input
              class="mt-1"
              type="radio"
              name="db-tls-mode"
              value={m.value}
              bind:group={tlsMode}
              data-testid={`db-tls-mode-${m.value}`}
            />
            <span class="flex flex-col">
              <span>{m.label}</span>
              <span class="text-xs text-muted-foreground">{m.description}</span>
            </span>
          </label>
        {/each}
      </fieldset>
      {#if isVerifyMode(tlsMode)}
        <label class="flex flex-col gap-1 text-sm">
          <span class="text-muted-foreground">CA 証明書(PEM)</span>
          <textarea
            class="resize-y rounded-lg border border-border bg-muted px-2.5 py-2 font-mono text-xs text-foreground"
            rows="5"
            placeholder={"-----BEGIN CERTIFICATE-----\n…\n-----END CERTIFICATE-----"}
            bind:value={caPem}
            data-testid="db-tls-ca-pem"
          ></textarea>
          <input
            class="text-xs"
            type="file"
            accept=".pem,.crt,.cer"
            onchange={loadCaFile}
            data-testid="db-tls-ca-file"
          />
          {#if caFileErr}
            <span class="text-xs text-destructive" role="status" data-testid="db-tls-ca-file-error">{caFileErr}</span>
          {/if}
          <span class="text-xs text-muted-foreground">
            OS のストアにある CA に加えて信頼します。私的 CA を OS に入れていない場合に使います。
          </span>
          {#if needsCa}
            <span class="text-xs text-destructive" data-testid="db-tls-android-hint">
              Android では OS の CA を使えません。CA 証明書(PEM)を入力してください。
            </span>
          {/if}
        </label>
      {/if}
    </div>
    <p class="mt-2 mb-0 text-xs text-muted-foreground">
      「データ」設定の「ノートキャッシュのサイズ上限(MB)」は、この{mode === "postgres" ? "PostgreSQL" : "MySQL/MariaDB"}バックエンドには
      適用されません(バイト単位でのサイズ管理は未対応です)。保持件数上限・保持日数上限は
      引き続き有効です。
    </p>
  {/if}
{/if}

<div class="mt-3 flex items-center justify-end gap-3">
  {#if saved}<span class="text-sm text-[var(--success)]">切り替えました</span>{/if}
  <Button type="button" disabled={busy || loading || missingCa} onclick={save}>{busy ? "接続確認中…" : "保存して切り替え"}</Button>
</div>
{#if err}<p class="mt-2 mb-0 text-sm text-destructive" role="alert">{dbErrorLabel(err)}: {err}</p>{/if}
