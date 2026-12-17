<script lang="ts">
  // プラグインのコード欄(Issue #559)。CodeMirror 6 に、行番号と JavaScript の色分けを足したもの。
  // `value` はマウント時の文書になり、その後は編集した内容を書き戻すだけ。
  import { onMount } from "svelte";
  import { EditorState } from "@codemirror/state";
  import { EditorView, keymap, lineNumbers } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
  import { javascript } from "@codemirror/lang-javascript";
  import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
  import { tags } from "@lezer/highlight";

  let { value = $bindable(""), ariaLabel }: { value: string; ariaLabel: string } = $props();

  let host = $state<HTMLDivElement>();

  const highlight = HighlightStyle.define([
    { tag: [tags.keyword, tags.bool, tags.null], color: "var(--accent)" },
    { tag: [tags.string, tags.number], color: "color-mix(in srgb, var(--accent) 50%, var(--text))" },
    { tag: tags.comment, color: "var(--text-dim)", fontStyle: "italic" },
  ]);
  const theme = EditorView.theme({
    "&": { fontSize: "0.75rem", color: "var(--text)" },
    ".cm-scroller": {
      // app.css のコードブロックと同じ並びにする。`--font-mono`(Menlo などを含む)は、WebKitGTK の
      // 環境によっては先頭の候補がプロポーショナルに解決されて、後ろの monospace まで届かない。
      fontFamily: "ui-monospace, monospace",
      lineHeight: "1.5",
      height: "50vh",
    },
    ".cm-content": { caretColor: "var(--text)" },
    ".cm-gutters": { backgroundColor: "transparent", color: "var(--text-dim)", border: "none" },
  });

  onMount(() => {
    if (!host) return;
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          lineNumbers(),
          history(),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          javascript(),
          syntaxHighlighting(highlight),
          theme,
          EditorView.contentAttributes.of({
            "aria-label": ariaLabel,
            autocapitalize: "off",
            autocorrect: "off",
            spellcheck: "false",
          }),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) value = u.state.doc.toString();
          }),
        ],
      }),
    });
    return () => view.destroy();
  });
</script>

<div class="overflow-hidden rounded border border-border bg-muted" bind:this={host}></div>
