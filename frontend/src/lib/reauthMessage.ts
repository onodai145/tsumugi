/// 再認証画面の説明文(AddAccount.svelte の再認証フロー)。
/// needsLogin が true なら、設定のインポートで追加されたトークンなしのアカウント。
/// false なら、トークンはあるがスコープ更新などで取り直すアカウント。
import { t } from "./i18n";

export function reauthMessage(needsLogin: boolean): string {
  return needsLogin
    ? t("lib_reauth_imported")
    : t("lib_reauth_scope");
}
