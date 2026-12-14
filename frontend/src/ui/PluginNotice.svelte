<script lang="ts">
  // プラグインの結果の通知(Issue #559)。文字列はプラグイン由来なので、テキストとしてだけ出す。
  import { t } from "../lib/i18n";
  import { X } from "@lucide/svelte";
  import { Button } from "$lib/components/ui/button";
  import { portal } from "../lib/portal";
  import { dismissNotice, plugins } from "../lib/plugins.svelte";

  // 成功の通知は自動で消す。エラーは閉じるまで残す。
  $effect(() => {
    const n = plugins.notice;
    if (!n || n.error) return;
    const timer = setTimeout(dismissNotice, 5000);
    return () => clearTimeout(timer);
  });
</script>

{#if plugins.notice}
  <div
    class="fixed bottom-[max(1rem,var(--safe-bottom))] left-1/2 z-[1030] flex w-max max-w-[min(480px,92vw)] -translate-x-1/2 items-start gap-2 rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground shadow-[0_8px_24px_rgba(0,0,0,0.25)]"
    use:portal
    role={plugins.notice.error ? "alert" : "status"}
    data-testid="plugin-notice"
  >
    <span
      class="max-h-[40vh] min-w-0 overflow-y-auto whitespace-pre-wrap break-words"
      class:text-destructive={plugins.notice.error}>{plugins.notice.text}</span
    >
    <Button variant="ghost" size="icon-xs" class="flex-none" title={t("common_close")} onclick={dismissNotice}
      ><X size={12} /></Button
    >
  </div>
{/if}
