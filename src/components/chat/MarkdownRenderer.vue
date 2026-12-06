<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import MarkdownIt from "markdown-it";
import DOMPurify from "dompurify";
import katex from "katex";
import "katex/dist/katex.min.css";
import { createHighlighter, type Highlighter } from "shiki";
import mermaid from "mermaid";
import { useSettingsStore } from "@/stores/settings";

const props = defineProps<{
  source: string;
  highlightQuery?: string;
}>();

const settingsStore = useSettingsStore();
const containerRef = ref<HTMLElement | null>(null);
const renderedHtml = ref("");

let highlighterPromise: Promise<Highlighter> | null = null;
const LOADED_LANGS = [
  "typescript",
  "javascript",
  "csharp",
  "cpp",
  "c",
  "rust",
  "python",
  "json",
  "yaml",
  "toml",
  "bash",
  "powershell",
  "html",
  "css",
  "sql",
  "glsl",
  "hlsl",
  "lua",
  "markdown",
  "diff",
];

function getHighlighter(): Promise<Highlighter> {
  if (!highlighterPromise) {
    highlighterPromise = createHighlighter({
      themes: ["github-dark-default", "github-light-default"],
      langs: LOADED_LANGS,
    });
  }
  return highlighterPromise;
}

const md = new MarkdownIt({
  html: false,
  linkify: true,
  breaks: true,
  typographer: false,
});

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function renderMathPlaceholders(raw: string): {
  text: string;
  mathMap: Map<string, string>;
} {
  const mathMap = new Map<string, string>();
  let idx = 0;

  // Preserve fenced code blocks untouched
  const codePlaceholders = new Map<string, string>();
  let cIdx = 0;
  let protectedText = raw.replace(/```[\s\S]*?```/g, (block) => {
    const token = `@@GDA_CODE_${cIdx++}@@`;
    codePlaceholders.set(token, block);
    return token;
  });

  // Display math $$...$$
  protectedText = protectedText.replace(
    /\$\$([\s\S]+?)\$\$/g,
    (_m, expr: string) => {
      const token = `@@GDA_MATH_${idx++}@@`;
      try {
        mathMap.set(
          token,
          katex.renderToString(expr.trim(), {
            displayMode: true,
            throwOnError: false,
          })
        );
      } catch {
        mathMap.set(token, escapeHtml(expr));
      }
      return token;
    }
  );

  // Inline math $...$
  protectedText = protectedText.replace(
    /(?<!\\)\$([^\n$]+?)\$/g,
    (_m, expr: string) => {
      const token = `@@GDA_MATH_${idx++}@@`;
      try {
        mathMap.set(
          token,
          katex.renderToString(expr.trim(), {
            displayMode: false,
            throwOnError: false,
          })
        );
      } catch {
        mathMap.set(token, escapeHtml(expr));
      }
      return token;
    }
  );

  for (const [token, block] of codePlaceholders.entries()) {
    protectedText = protectedText.replace(token, block);
  }

  return { text: protectedText, mathMap };
}

function currentThemeName(): "github-dark-default" | "github-light-default" {
  const attr = document.documentElement.getAttribute("data-theme");
  return attr === "light" ? "github-light-default" : "github-dark-default";
}

async function renderMarkdown() {
  const src = props.source ?? "";
  if (!src.trim()) {
    renderedHtml.value = "";
    return;
  }

  const { text, mathMap } = renderMathPlaceholders(src);
  const hl = await getHighlighter().catch(() => null);
  const theme = currentThemeName();

  md.renderer.rules.fence = (tokens, idx) => {
    const token = tokens[idx];
    const info = token.info.trim().split(/\s+/)[0]?.toLowerCase() || "text";
    const code = token.content;

    if (info === "mermaid") {
      const encoded = encodeURIComponent(code);
      return `<div class="gda-mermaid-host my-2 p-3 rounded-lg border" style="border-color:var(--ds-border-default);background:var(--ds-bg-secondary)" data-mermaid="${encoded}"><pre class="text-xs font-mono">${escapeHtml(code)}</pre></div>`;
    }

    let bodyHtml = `<pre><code>${escapeHtml(code)}</code></pre>`;
    if (hl && LOADED_LANGS.includes(info)) {
      try {
        bodyHtml = hl.codeToHtml(code, { lang: info, theme });
      } catch {
        // Fallback plain pre
      }
    }

    const encodedCopy = encodeURIComponent(code);
    return `<div class="gda-code-block"><div class="gda-code-header"><span>${escapeHtml(info)}</span><button type="button" class="gda-copy-btn" data-copy-code="${encodedCopy}">复制</button></div>${bodyHtml}</div>`;
  };

  let html = md.render(text);
  for (const [token, mathHtml] of mathMap.entries()) {
    html = html.replace(token, mathHtml);
  }

  const clean = DOMPurify.sanitize(html, {
    ADD_ATTR: ["data-copy-code", "data-mermaid", "target", "rel"],
    ADD_TAGS: ["semantics", "annotation", "mrow", "mi", "mo", "mn", "msup", "msub", "mfrac", "msqrt"],
  });

  if (props.highlightQuery?.trim()) {
    const q = props.highlightQuery
      .trim()
      .replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const re = new RegExp(`(>[^<]*?)(${q})`, "gi");
    renderedHtml.value = clean.replace(
      re,
      '$1<mark class="gda-search-hit">$2</mark>'
    );
  } else {
    renderedHtml.value = clean;
  }

  await renderMermaidBlocks();
}

async function renderMermaidBlocks() {
  await Promise.resolve();
  const root = containerRef.value;
  if (!root) return;
  const hosts = root.querySelectorAll<HTMLElement>("[data-mermaid]");
  if (hosts.length === 0) return;

  const isLight =
    document.documentElement.getAttribute("data-theme") === "light";
  mermaid.initialize({
    startOnLoad: false,
    theme: isLight ? "default" : "dark",
    securityLevel: "strict",
  });

  for (let i = 0; i < hosts.length; i += 1) {
    const host = hosts[i];
    const encoded = host.getAttribute("data-mermaid");
    if (!encoded) continue;
    try {
      const code = decodeURIComponent(encoded);
      const id = `gda-mmd-${Date.now()}-${i}`;
      const { svg } = await mermaid.render(id, code);
      host.innerHTML = svg;
    } catch {
      // Keep raw code fallback if diagram syntax is incomplete while streaming
    }
  }
}

function handleClick(e: MouseEvent) {
  const target = e.target as HTMLElement | null;
  const btn = target?.closest<HTMLButtonElement>("[data-copy-code]");
  if (!btn) return;
  const encoded = btn.getAttribute("data-copy-code");
  if (!encoded) return;
  void navigator.clipboard.writeText(decodeURIComponent(encoded));
  const orig = btn.textContent;
  btn.textContent = "已复制";
  window.setTimeout(() => {
    btn.textContent = orig ?? "复制";
  }, 1400);
}

watch(
  () => [props.source, props.highlightQuery, settingsStore.settings.theme],
  () => {
    void renderMarkdown();
  },
  { immediate: true }
);

onMounted(() => {
  void renderMermaidBlocks();
});
</script>

<template>
  <div
    ref="containerRef"
    class="gda-prose"
    @click="handleClick"
    v-html="renderedHtml"
  />
</template>
