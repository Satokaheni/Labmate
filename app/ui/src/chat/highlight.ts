// Syntax colours for code blocks. Shiki runs on its JavaScript regex engine, because the app's
// Content Security Policy blocks WebAssembly. Languages and the two themes load on first use, so
// the main bundle does not carry them.
import { createHighlighterCore, type HighlighterCore } from 'shiki/core';
import { createJavaScriptRegexEngine } from 'shiki/engine/javascript';

/** Longer blocks stay plain: highlighting them costs more than they gain. */
export const MAX_HIGHLIGHT_LINES = 2000;

const THEMES = { light: 'github-light', dark: 'github-dark' } as const;

type Loader = () => Promise<unknown>;

const LANGUAGES: Record<string, Loader> = {
  python: () => import('shiki/dist/langs/python.mjs'),
  rust: () => import('shiki/dist/langs/rust.mjs'),
  typescript: () => import('shiki/dist/langs/typescript.mjs'),
  javascript: () => import('shiki/dist/langs/javascript.mjs'),
  bash: () => import('shiki/dist/langs/shellscript.mjs'),
  json: () => import('shiki/dist/langs/json.mjs'),
  toml: () => import('shiki/dist/langs/toml.mjs'),
  yaml: () => import('shiki/dist/langs/yaml.mjs'),
  latex: () => import('shiki/dist/langs/latex.mjs'),
  csharp: () => import('shiki/dist/langs/csharp.mjs'),
};

let highlighter: Promise<HighlighterCore> | null = null;
const loading = new Map<string, Promise<void>>();
const cache = new Map<string, string>();

function core(): Promise<HighlighterCore> {
  if (!highlighter) {
    highlighter = createHighlighterCore({
      engine: createJavaScriptRegexEngine(),
      themes: [() => import('shiki/dist/themes/github-light.mjs'), () => import('shiki/dist/themes/github-dark.mjs')],
      langs: [],
    });
  }
  return highlighter;
}

function ensureLanguage(hl: HighlighterCore, lang: string, load: Loader): Promise<void> {
  if (hl.getLoadedLanguages().includes(lang)) return Promise.resolve();
  let pending = loading.get(lang);
  if (!pending) {
    pending = hl.loadLanguage(load as Parameters<HighlighterCore['loadLanguage']>[0]);
    loading.set(lang, pending);
  }
  return pending;
}

const key = (lang: string, code: string) => `${lang}\u0000${code}`;

/** HTML with both themes' colours as variables, or null when the block stays plain. */
export async function highlight(lang: string, code: string): Promise<string | null> {
  const load = LANGUAGES[lang];
  if (!load) return null;
  if (code.split('\n').length > MAX_HIGHLIGHT_LINES) return null;
  const k = key(lang, code);
  const hit = cache.get(k);
  if (hit !== undefined) return hit;
  const hl = await core();
  await ensureLanguage(hl, lang, load);
  const html = hl.codeToHtml(code, { lang, themes: THEMES, defaultColor: false });
  cache.set(k, html);
  return html;
}

/** The highlighted HTML if it is ready already, so a re-render does not flash plain text. */
export function cachedHighlight(lang: string, code: string): string | undefined {
  return cache.get(key(lang, code));
}
