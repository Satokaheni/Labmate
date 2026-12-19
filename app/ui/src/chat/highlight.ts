// Syntax colours for code blocks. Shiki runs on its JavaScript regex engine, because the app's
// Content Security Policy blocks WebAssembly. Languages and the two themes load on first use, so
// the main bundle does not carry them.
import { createHighlighterCore, type HighlighterCore } from 'shiki/core';
import { createJavaScriptRegexEngine } from 'shiki/engine/javascript';

/** Longer blocks stay plain: highlighting them costs more than they gain. */
export const MAX_HIGHLIGHT_LINES = 2000;
/** Blocks with more characters, or with one longer line, stay plain too: one long line can stall a frame. */
export const MAX_HIGHLIGHT_CHARS = 100_000;
export const MAX_HIGHLIGHT_LINE = 5000;
/** Highlighted blocks kept at once; the oldest goes first. */
const MAX_CACHED = 200;

/** The short names models write, as the names the highlighter knows. */
const ALIASES: Record<string, string> = {
  py: 'python',
  js: 'javascript',
  ts: 'typescript',
  sh: 'bash',
  shell: 'bash',
  zsh: 'bash',
  yml: 'yaml',
  rs: 'rust',
  cs: 'csharp',
  tex: 'latex',
};

function languageOf(lang: string): string {
  const name = lang.trim().toLowerCase();
  return ALIASES[name] ?? name;
}

function tooBig(code: string): boolean {
  if (code.length > MAX_HIGHLIGHT_CHARS) return true;
  const lines = code.split('\n');
  return lines.length > MAX_HIGHLIGHT_LINES || lines.some((line) => line.length > MAX_HIGHLIGHT_LINE);
}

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
  const name = languageOf(lang);
  const load = LANGUAGES[name];
  if (!load) return null;
  if (tooBig(code)) return null;
  const k = key(name, code);
  const hit = cache.get(k);
  if (hit !== undefined) return hit;
  const hl = await core();
  await ensureLanguage(hl, name, load);
  const html = hl.codeToHtml(code, { lang: name, themes: THEMES, defaultColor: false });
  if (cache.size >= MAX_CACHED) cache.delete(cache.keys().next().value as string);
  cache.set(k, html);
  return html;
}

/** The highlighted HTML if it is ready already, so a re-render does not flash plain text. */
export function cachedHighlight(lang: string, code: string): string | undefined {
  return cache.get(key(languageOf(lang), code));
}
