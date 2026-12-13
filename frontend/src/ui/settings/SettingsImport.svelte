<script lang="ts">
  import { t } from "../../lib/i18n";
  import { Button } from "$lib/components/ui/button";
  import ConfirmDialog from "../ConfirmDialog.svelte";
  import { commands, unwrap, fileErrorMessage, type ImportPreview } from "../../lib/ipc";

  // 設定のインポート一式(ボタン・ファイル選択・確認ダイアログ・取り込み・リロード)。
  // 設定タブ(SettingsTransfer)と、アカウント0件の新規インストール時のアカウント追加画面で共有する。
  let {
    // インポート後にWebViewを読み込み直す。テストでは差し替える。
    reload = () => window.location.reload(),
    // 親側の都合で押せなくしたいとき(エクスポート中など)。
    disabled = false,
    // 新しい試行の開始時にnull、失敗時にエラー文字列で呼ばれる。
    onerror,
    // 処理中かどうか。親が他のボタンの無効化に使う。
    busy = $bindable(false),
  }: {
    reload?: () => void;
    disabled?: boolean;
    onerror?: (message: string | null) => void;
    busy?: boolean;
  } = $props();

  let pendingFileId = $state<string | null>(null);
  let preview = $state<ImportPreview | null>(null);

  function previewMessage(p: ImportPreview): string {
    const lines = [t("settings_import_summary", { columns: p.columnCount, accounts: p.accountCount })];
    if (p.accountsNeedingLogin > 0) {
      lines.push(t("settings_import_needs_login", { count: p.accountsNeedingLogin, shown: p.accountsNeedingLogin }));
    }
    if (p.hasCustomCss) lines.push(t("settings_import_has_custom_css"));
    if (p.hasCustomThemes) lines.push(t("settings_import_has_custom_themes"));
    if (p.hasCustomEndpoints) {
      lines.push(t("settings_import_has_custom_endpoints"));
    }
    lines.push(t("settings_import_replaces"));
    return lines.join("\n");
  }

  async function pickImportFile() {
    onerror?.(null);
    busy = true;
    try {
      // ダイアログと検証は Rust 側で行う(Issue #612)。キャンセルなら null。
      const picked = await unwrap(commands.pickSettingsImport());
      if (!picked) return;
      preview = picked.preview;
      pendingFileId = picked.file.id;
    } catch (e) {
      onerror?.(String(e));
    } finally {
      busy = false;
    }
  }

  function cancelImport() {
    pendingFileId = null;
    preview = null;
  }

  async function confirmImport() {
    // 二重確定を避けるため、importSettingsを呼ぶ前に同期的に保留中の識別子を消す。
    const fileId = pendingFileId;
    cancelImport();
    if (!fileId) return;
    onerror?.(null);
    busy = true;
    try {
      await unwrap(commands.importSettings(fileId));
      reload();
    } catch (e) {
      onerror?.(fileErrorMessage(e));
    } finally {
      busy = false;
    }
  }
</script>

<Button type="button" variant="outline" disabled={busy || disabled} onclick={pickImportFile}>{t("settings_import_button")}</Button>

{#if preview && pendingFileId}
  <ConfirmDialog
    title={t("settings_import_title")}
    message={previewMessage(preview)}
    confirmLabel={t("settings_import_confirm")}
    danger
    onConfirm={confirmImport}
    onCancel={cancelImport}
  />
{/if}
