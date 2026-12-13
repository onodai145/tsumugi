<script lang="ts">
  import { t } from "../lib/i18n";
  import type { MfmNode } from "mfm-js";
  import Self from "./MfmNode.svelte";
  import CustomEmoji from "./CustomEmoji.svelte";
  import UnicodeEmoji from "./UnicodeEmoji.svelte";
  import Sparkle from "./Sparkle.svelte";
  import CodeBlock from "./CodeBlock.svelte";
  import { ExternalLink, Search } from "@lucide/svelte";
  import { mfmFn, isKnownFn } from "../lib/mfm";
  import { nyaize } from "../lib/nyaize";
  import { openProfile } from "../lib/profileModal.svelte";
  import { cachedAvatarUrl, fetchAvatarUrl } from "../lib/mentionAvatar";
  import { app } from "../lib/store.svelte";
  import { buildSearchUrl } from "../lib/searchEngine";
  import { formatDateTime } from "../lib/format";

  // nyaize: 投稿者が isCat のとき本文テキストを にゃん語化する（本家 :nyaize="'respect'" 相当）。
  // link/quote/plain の中身は本家同様 nyaize しない（disableNyaize）。
  let {
    node,
    emojis = {},
    nyaize: shouldNyaize = false,
  }: { node: MfmNode; emojis?: Record<string, string>; nyaize?: boolean } = $props();

  // props はノード種別ごとに異なるため any 経由でアクセス
  // eslint-disable-next-line @typescript-eslint/no-explicit-any -- props はノード種別ごとに形が違う
  const p = $derived((node as any).props ?? {});
  const children = $derived<MfmNode[]>((node as { children?: MfmNode[] }).children ?? []);
  // fn ノード（$[name.args ...]）の装飾。本家は全 fn に一律 display:inline-block を付与する。
  const fn = $derived(
    node.type === "fn"
      ? mfmFn(p.name, p.args ?? {}, app.ui.mfmAnimationEnabled ?? true)
      : { class: "", style: "" },
  );
  const fnKnown = $derived(node.type !== "fn" || isKnownFn(p.name));

  // $[ruby base reading]。本家準拠: 子が単一テキストなら空白で base/rt を分割、
  // それ以外は末尾テキストを rt、残りを base として描画する。
  function rubyParts(cs: MfmNode[]): { base: MfmNode[]; baseText?: string; rt: string } {
    if (cs.length === 1 && cs[0].type === "text") {
      const t = String((cs[0] as { props?: { text?: unknown } }).props?.text ?? "");
      const sp = t.split(" ");
      return { base: [], baseText: sp[0], rt: sp[1] ?? "" };
    }
    const last = cs[cs.length - 1];
    const rt = last && last.type === "text" ? String((last as { props?: { text?: unknown } }).props?.text ?? "").trim() : "";
    return { base: cs.slice(0, -1), rt };
  }
  const ruby = $derived(
    node.type === "fn" && p.name === "ruby" ? rubyParts(children) : null,
  );
  const rubyBaseOriginal = $derived(ruby?.baseText);
  const rubyBaseText = $derived(
    ruby?.baseText !== undefined ? (shouldNyaize ? nyaize(ruby.baseText) : ruby.baseText) : undefined,
  );
  const rubyRtOriginal = $derived(ruby?.rt ?? "");
  const rubyRt = $derived(ruby ? (shouldNyaize ? nyaize(ruby.rt) : ruby.rt) : "");

  // $[unixtime <epoch秒>]。子テキストの数値をローカル日時で表示する。
  const unixMs = $derived.by(() => {
    if (node.type !== "fn" || p.name !== "unixtime") return NaN;
    const t = parseInt(String((children[0] as { props?: { text?: unknown } } | undefined)?.props?.text ?? ""), 10);
    return Number.isFinite(t) ? t * 1000 : NaN;
  });
  const unixLabel = $derived(Number.isFinite(unixMs) ? formatDateTime(new Date(unixMs)) : "");

  // mentionノードのアバターURL。未取得はundefined、解決失敗/アバター無しはnull。
  let mentionAvatarUrl = $state<string | null | undefined>(undefined);
  // 低帯域幅モード(Issue #591)では、メンションのアバターも取得・描画しない(名前だけを出す)。
  const showMentionAvatar = $derived(!(app.ui.lowBandwidth ?? false) && !!mentionAvatarUrl);

  $effect(() => {
    if (node.type !== "mention" || (app.ui.lowBandwidth ?? false)) return;
    const username = String(p.username ?? "");
    const host = (p.host as string | null | undefined) ?? null;
    const cached = cachedAvatarUrl(username, host);
    if (cached !== undefined) {
      mentionAvatarUrl = cached;
      return;
    }
    let cancelled = false;
    fetchAvatarUrl(username, host)
      .then((url) => {
        if (!cancelled) mentionAvatarUrl = url;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  });
</script>

{#if node.type === "text"}
  {@const original = String(p.text ?? "")}
  {@const text = shouldNyaize ? nyaize(original) : original}
  {#if shouldNyaize}
    {@const originalLines = original.split("\n")}
    {#each text.split("\n") as line, i}{#if i > 0}<br />{/if}<span data-original-text={originalLines[i]}>{line}</span>{/each}
  {:else}
    {#each text.split("\n") as line, i}{#if i > 0}<br />{/if}{line}{/each}
  {/if}
{:else if node.type === "bold"}
  <b>{#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}</b>
{:else if node.type === "italic"}
  <i>{#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}</i>
{:else if node.type === "strike"}
  <s>{#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}</s>
{:else if node.type === "small"}
  <small>{#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}</small>
{:else if node.type === "center"}
  <div style="text-align:center">{#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}</div>
{:else if node.type === "quote"}
  <!-- 本家準拠: quote 内は nyaize しない（disableNyaize） -->
  <blockquote class="mfm-quote">{#each children as c}<Self node={c} {emojis} />{/each}</blockquote>
{:else if node.type === "fn"}
  {#if ruby}
    <ruby>{#if rubyBaseText !== undefined}{#if shouldNyaize}<span data-original-text={rubyBaseOriginal}>{rubyBaseText}</span>{:else}{rubyBaseText}{/if}{:else}{#each ruby.base as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}{/if}<rt>{#if shouldNyaize}<span data-original-text={rubyRtOriginal}>{rubyRt}</span>{:else}{rubyRt}{/if}</rt></ruby>
  {:else if p.name === "unixtime" && unixLabel}
    <span class="mfm-unixtime" title={unixLabel}>🕛 {unixLabel}</span>
  {:else if p.name === "sparkle"}
    <Sparkle>{#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}</Sparkle>
  {:else if p.name === "clickable"}
    <!-- プラグイン用イベント。機構が無いので中身のみ描画 -->
    {#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}
  {:else if fnKnown}
    <span class={fn.class} style={`display:inline-block;${fn.style}`}>{#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}</span>
  {:else}
    <!-- 未対応の MFM 関数: 本家準拠で $[name ...] をそのまま表示 -->
    <span>$[{p.name} {#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}]</span>
  {/if}
{:else if node.type === "url"}
  <a class="mfm-link" href={p.url} target="_blank" rel="noreferrer noopener">{p.url}<ExternalLink class="mfm-link-icon" size={12} /></a>
{:else if node.type === "link"}
  <!-- 本家準拠: リンクラベル内は nyaize しない（disableNyaize） -->
  <a class="mfm-link" href={p.url} target="_blank" rel="noreferrer noopener">{#each children as c}<Self node={c} {emojis} />{/each}<ExternalLink class="mfm-link-icon" size={12} /></a>
{:else if node.type === "mention"}
  <!-- role="button"だがButtonプリミティブ非経由のため、キーボードフォーカス時の視認性を
       Buttonのfocus-visibleパターン（スタイルガイド§7、border-ringは無枠のため省略）で個別に補う -->
  <span
    class="mfm-mention rounded-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
    class:mfm-mention-chip={showMentionAvatar}
    onclick={() => openProfile({ username: p.username, host: p.host ?? null })}
    role="button"
    tabindex="0"
    onkeydown={(e) => e.key === "Enter" && openProfile({ username: p.username, host: p.host ?? null })}
    style="cursor: pointer"
  >{#if showMentionAvatar}<img
      class="mfm-mention-avatar mr-1 inline-block h-4 w-4 rounded-[var(--avatar-radius,20%)] object-cover align-middle"
      src={mentionAvatarUrl}
      alt=""
      loading="lazy"
    />{/if}<span class="mfm-mention-name">@{p.username}</span>{#if p.host}<span
      class="mfm-mention-host">@{p.host}</span
    >{/if}</span>
{:else if node.type === "hashtag"}
  <span class="mfm-hashtag">#{p.hashtag}</span>
{:else if node.type === "emojiCode"}
  <CustomEmoji name={p.name} url={emojis[p.name]} />
{:else if node.type === "unicodeEmoji"}
  <UnicodeEmoji char={p.emoji} />
{:else if node.type === "inlineCode"}
  <code class="mfm-code">{p.code}</code>
{:else if node.type === "blockCode"}
  <CodeBlock code={p.code} lang={p.lang ?? null} />
{:else if node.type === "mathInline" || node.type === "mathBlock"}
  <code class="mfm-code">{p.formula}</code>
{:else if node.type === "search"}
  <!-- 本家準拠: 「<クエリ> 検索」を検索ボックス風UIとして描画する -->
  <a
    class="mfm-search focus-visible:ring-3 focus-visible:ring-ring/50"
    href={buildSearchUrl(app.ui.searchEngineUrl, p.query)}
    target="_blank"
    rel="noreferrer noopener"
  >
    <span class="mfm-search-query">{p.query}</span>
    <span class="mfm-search-button"><Search size={14} />{t("common_search")}</span>
  </a>
{:else if node.type === "plain"}
  <!-- 本家準拠: $[plain ...] 内は nyaize しない（disableNyaize） -->
  {#each children as c}<Self node={c} {emojis} />{/each}
{:else}
  <!-- 未対応ノード: 子があれば描画 -->
  {#each children as c}<Self node={c} {emojis} nyaize={shouldNyaize} />{/each}
{/if}
