import { readdirSync, readFileSync, statSync } from 'node:fs';
import { extname, join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

// Source rules for app/. Paths are relative to app/.
const APP = fileURLToPath(new URL('../..', import.meta.url));
const ROOTS = ['ui/src', 'src-tauri/src'].map((r) => join(APP, r));
const TOKENS = join(APP, 'ui/src/styles/tokens.css');
const LIMIT = 350;

// CSS named colours. `transparent`, `currentColor` and `inherit` are not listed.
const NAMED_LIST = `aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue
blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan
darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen
darkorange darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey
darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite
forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink
indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral
lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen
lightskyblue lightslategray lightslategrey lightsteelblue lightyellow lime limegreen linen magenta
maroon mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue
mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin
navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen
paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple rebeccapurple red
rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue slateblue
slategray slategrey snow springgreen steelblue tan teal thistle tomato turquoise violet wheat white
whitesmoke yellow yellowgreen`;
const NAMED = NAMED_LIST.split(/\s+/);
const NAMED_SET = new Set(NAMED);
const NAMED_RE = new RegExp(`(?<![\\w-])(?:${NAMED.join('|')})(?![\\w-])`, 'i');

// A hex colour: # plus 3, 4, 6 or 8 digits. Not after a word, &, ., # or -,
// so `&#8217;` and `this.#add` are not hits.
const HEX_RE = /(?<![\w&.#-])#([0-9a-fA-F]+)(?![\w-])/g;
const HEX_LENGTHS = new Set([3, 4, 6, 8]);
const FUNC_RE = /(?<![\w-])(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(/i;
const FUNC_START_RE = /^(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(/i;
// Props and attributes whose value is a style. Matched against the key name.
const STYLE_KEY_RE = /colou?r|background|border|outline|fill|stroke|shadow|gradient|caret|accent|decoration/i;
const KEY_RE = /(?<![\w$.])([A-Za-z][\w-]*)\s*[:=]\s*/g;
const CSS_DECL_RE = /([\w-]+)\s*:\s*([^;{}]+)[;}]/g;
const TAURI_RE = /\b(?:from|import|require)\s*\(?\s*['"`]@tauri-apps\//g;

type Lang = 'ts' | 'css' | 'rs';
interface Literal {
  text: string;
  line: number;
}
interface Scanned {
  code: string; // comments blanked, string literals kept verbatim
  masked: string; // as code, but string contents blanked: keys are found here
  strings: Literal[];
}

function langOf(path: string): Lang {
  const ext = extname(path);
  return ext === '.css' ? 'css' : ext === '.rs' ? 'rs' : 'ts';
}

// A small scanner, not a parser. Comments are blanked so they cannot hit.
// In Rust a single quote is only a char literal when it closes at once, so
// lifetimes are not read as strings. A line-ending breaks an unclosed string.
function scan(src: string, lang: Lang): Scanned {
  const out: string[] = [];
  const masked: string[] = [];
  const strings: Literal[] = [];
  const blank = (s: string) => s.replace(/[^\n]/g, ' ');
  let line = 1;
  let i = 0;
  while (i < src.length) {
    const c = src[i];
    const next = src[i + 1];
    if (c === '/' && next === '*') {
      const end = src.indexOf('*/', i + 2);
      const stop = end < 0 ? src.length : end + 2;
      const chunk = src.slice(i, stop);
      out.push(blank(chunk));
      masked.push(blank(chunk));
      line += (chunk.match(/\n/g) ?? []).length;
      i = stop;
      continue;
    }
    if (lang !== 'css' && c === '/' && next === '/') {
      const nl = src.indexOf('\n', i);
      const stop = nl < 0 ? src.length : nl;
      out.push(blank(src.slice(i, stop)));
      masked.push(blank(src.slice(i, stop)));
      i = stop;
      continue;
    }
    const isQuote = c === '"' || c === "'" || (c === '`' && lang === 'ts');
    if (isQuote && c === "'" && lang === 'rs' && !/^'(?:\\[^\n]{1,8}|[^'\\\n])'/.test(src.slice(i, i + 12))) {
      out.push(c);
      masked.push(c);
      i++;
      continue;
    }
    if (isQuote) {
      let j = i + 1;
      while (j < src.length && src[j] !== c) {
        if (src[j] === '\\') j++;
        else if (src[j] === '\n' && c !== '`') break;
        j++;
      }
      const closed = j < src.length && src[j] === c;
      const stop = closed ? j + 1 : j;
      const raw = src.slice(i, stop);
      strings.push({ text: src.slice(i + 1, closed ? j : stop), line });
      out.push(raw);
      masked.push(c + blank(src.slice(i + 1, closed ? j : stop)) + (closed ? c : ""));
      line += (raw.match(/\n/g) ?? []).length;
      i = stop;
      continue;
    }
    out.push(c);
    masked.push(c);
    if (c === "\n") line++;
    i++;
  }
  return { code: out.join(''), masked: masked.join(''), strings };
}

function lineOf(code: string, index: number): number {
  return code.slice(0, index).split('\n').length;
}

// The text after a style key, up to an unquoted , ; } > or line end.
function valueSpan(rest: string): string {
  let quote: string | null = null;
  for (let i = 0; i < rest.length; i++) {
    const c = rest[i];
    if (quote) {
      if (c === '\\') i++;
      else if (c === quote) quote = null;
      continue;
    }
    if (c === '"' || c === "'" || c === '`') quote = c;
    else if (c === ',' || c === ';' || c === '}' || c === '>' || c === '\n') return rest.slice(0, i);
  }
  return rest;
}

function valueHit(text: string): boolean {
  for (const m of text.matchAll(HEX_RE)) {
    if (HEX_LENGTHS.has(m[1].length)) return true;
  }
  return FUNC_RE.test(text) || NAMED_RE.test(text);
}

// A whole string literal that is one colour: `'crimson'`, `'#fff'`, `'rgb(...)'`.
// Plain text that only contains a colour word is not a hit. Trade-off: a bare
// string such as `kind === "red"` is a hit too; that is kept, because a colour
// in a style is the bigger risk. Only string literals and CSS values are checked,
// so visible JSX text is never a hit.
function wholeLiteralHit(text: string): boolean {
  const t = text.trim();
  if (/^#[0-9a-fA-F]+$/.test(t) && HEX_LENGTHS.has(t.length - 1)) return true;
  return NAMED_SET.has(t.toLowerCase()) || FUNC_START_RE.test(t);
}

// Returns the 1-based line of each colour hit.
function colourHitLines(path: string, text: string): number[] {
  const lang = langOf(path);
  const { code, masked, strings } = scan(text, lang);
  const hits: number[] = [];
  if (lang === 'css') {
    for (const m of code.matchAll(CSS_DECL_RE)) {
      if (valueHit(m[2])) hits.push(lineOf(code, m.index));
    }
    return hits;
  }
  for (const s of strings) {
    if (wholeLiteralHit(s.text)) hits.push(s.line);
  }
  if (lang === 'ts') {
    for (const m of masked.matchAll(KEY_RE)) {
      if (!STYLE_KEY_RE.test(m[1])) continue;
      const start = m.index + m[0].length;
      const len = valueSpan(masked.slice(start)).length;
      for (const s of code.slice(start, start + len).matchAll(/(['"`])((?:\\.|(?!\1)[^\\])*)\1/g)) {
        if (valueHit(s[2])) hits.push(lineOf(code, m.index));
      }
    }
  }
  return [...new Set(hits)].sort((a, b) => a - b);
}

function colourHits(path: string, text: string): string[] {
  return colourHitLines(path, text).map((line) => `${path}:${line}`);
}

function tauriHits(path: string, text: string): string[] {
  const { code } = scan(text, 'ts');
  return [...code.matchAll(TAURI_RE)].map((m) => `${path}:${lineOf(code, m.index)}`);
}

// Counts lines the way an editor does: a trailing newline ends the last line.
function lineCount(text: string): number {
  const lines = text.split('\n');
  return text.endsWith('\n') ? lines.length - 1 : lines.length;
}

function limitHits(path: string, text: string): string[] {
  const n = lineCount(text);
  return n > LIMIT ? [`${path} (${n} lines)`] : [];
}

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

const isTest = (path: string) => /\.test\.tsx?$/.test(path);

function isExcludedFromLimit(path: string): boolean {
  const rel = relative(APP, path).split(sep);
  return isTest(path) || rel.includes('bindings') || rel.includes('fixtures');
}

const ALL_SOURCE = ROOTS.flatMap(walk).filter((p) => /\.(ts|tsx|css|rs)$/.test(p));

// Planted samples are joined at runtime, so this file never holds the text
// it looks for (for example a style key next to a colour string).
const join2 = (...parts: string[]) => parts.join('');

describe('rules', () => {
  it('no_colours_outside_tokens', () => {
    const hits = ALL_SOURCE.filter((p) => p !== TOKENS).flatMap((p) =>
      colourHits(p, readFileSync(p, 'utf8')),
    );
    expect(hits).toEqual([]);
  });

  it('only_the_tauri_api_file_imports_tauri', () => {
    const api = join(APP, 'ui/src/api/tauri.ts');
    const hits = ALL_SOURCE.filter((p) => /\.tsx?$/.test(p) && !isTest(p) && p !== api).flatMap(
      (p) => tauriHits(p, readFileSync(p, 'utf8')),
    );
    expect(hits).toEqual([]);
  });

  it('no_file_is_over_350_lines', () => {
    const long = ALL_SOURCE.filter((p) => !isExcludedFromLimit(p)).flatMap((p) =>
      limitHits(relative(APP, p), readFileSync(p, 'utf8')),
    );
    expect(long).toEqual([]);
  });
});

// Built from pieces, so this file never holds a whole colour literal or a
// style key next to a colour: the scanner would flag the test itself.
const fn = (name: string, args: string) => `${name}(${args})`;
const cri = ['cri', 'mson'].join('');

describe('colour scan, planted cases that must be hits', () => {
  it('flags a colour name in a TS style object and a bare constant', () => {
    expect(colourHits('x.ts', "const s = { co" + "lor: 'red' };")).toEqual(['x.ts:1']);
    expect(colourHits('x.ts', `const ERR = '${cri}';`)).toEqual(['x.ts:1']);
  });

  it('flags a compound value and a ternary in TSX style values', () => {
    const edge = "<i style={{ bor" + "der: '1px solid red' }} />";
    const ternary = "<i style={{ co" + "lor: ok ? 'green' : 'var(--err)' }} />";
    expect(colourHits("x.tsx", edge)).toEqual(['x.tsx:1']);
    expect(colourHits('x.tsx', ternary)).toEqual(['x.tsx:1']);
  });

  it('flags a JSX style attribute value written as a name', () => {
    expect(colourHits('x.tsx', `<path fill="${cri}" />`)).toEqual(['x.tsx:1']);
  });

  it('flags a gradient and a value that sits on the line after its property', () => {
    const grad = `.a { background: ${fn("linear-gradient", "red,blue")}; }`;
    const wrapped = '.a {\n  co' + 'lor:\n    red;\n}';
    expect(colourHits('x.css', grad)).toEqual(['x.css:1']);
    expect(colourHits('x.css', wrapped)).toEqual(['x.css:2']);
  });

  it('flags hex, oklch, lab, lch and hwb values in CSS and in style strings', () => {
    expect(colourHits('x.css', '.a { color: #ff' + '00aa; }')).toHaveLength(1);
    expect(colourHits('x.css', `.a { color: ${fn('oklch', '0.7 0.1 200')}; }`)).toHaveLength(1);
    expect(colourHits('x.css', `.a { color: ${fn('lab', '50% 40 60')}; }`)).toHaveLength(1);
    expect(colourHits('x.css', `.a { color: ${fn('lch', '50% 40 60')}; }`)).toHaveLength(1);
    expect(colourHits('x.css', `.a { color: ${fn('hwb', '0 0% 0%')}; }`)).toHaveLength(1);
    expect(colourHits('x.tsx', "<i style={{ bor" + "der: '1px solid #ff00aa' }} />")).toHaveLength(1);
    expect(colourHits('x.tsx', `<i style={{ fi` + `ll: '${fn('oklch', '0.7 0.1 200')}' }} />`)).toHaveLength(1);
  });

  it('reports the line of the hit, and one line once, not the index among hits', () => {
    const text = 'const a = 1;\n\nconst s = { co' + "lor: 'red', fill: 'red' };";
    expect(colourHits('x.ts', text)).toEqual(['x.ts:3']);
  });
});

describe('colour scan, innocent text that must not be hits', () => {
  it('ignores comments in TS, Rust and CSS', () => {
    expect(colourHits('x.ts', '// see issue #6880\nconst a = 1;')).toEqual([]);
    expect(colourHits('x.rs', '/// Fixes #1234 in red\nfn main() {}')).toEqual([]);
    expect(colourHits('x.css', '/* Stopped: an orange dot, teal and #fff */ .a { }')).toEqual([]);
  });

  it('ignores entities, private members and issue numbers in strings', () => {
    expect(colourHits('x.tsx', '<p>don&#8217;t</p>')).toEqual([]);
    expect(colourHits('x.ts', 'this.#add(item);')).toEqual([]);
    expect(colourHits('x.ts', "const label = 'Fix #123';")).toEqual([]);
  });

  it('ignores a colour word in visible text or an ordinary string', () => {
    expect(colourHits('x.tsx', '<h2>Red team notes</h2>')).toEqual([]);
    expect(colourHits('x.ts', "const title = 'Red team notes';")).toEqual([]);
  });

  it('ignores allowed keywords and hex lengths that are not colours', () => {
    expect(colourHits('x.css', '.a { color: transparent; fill: currentColor; }')).toEqual([]);
    expect(colourHits('x.ts', "const n = '#12345';")).toEqual([]);
  });

  it('does not read a Rust lifetime as a string', () => {
    expect(colourHits('x.rs', "fn f<'a>(x: &'a str) -> &'a str { x }")).toEqual([]);
  });
});

describe('tauri scan', () => {
  it('flags a named import, a side-effect import and a dynamic import', () => {
    expect(tauriHits('x.ts', join2('import { invoke } from "@tauri-', 'apps/api/core";'))).toEqual(['x.ts:1']);
    expect(tauriHits('x.ts', join2('import "@tauri-', 'apps/api/core";'))).toEqual(['x.ts:1']);
    expect(tauriHits('x.ts', join2('const m = await import("@tauri-', 'apps/api");'))).toEqual(['x.ts:1']);
  });

  it('reports the right line and ignores words that only look like it', () => {
    expect(tauriHits('x.ts', join2('\n\nimport "@tauri-', 'apps/api/core";'))).toEqual(['x.ts:3']);
    expect(tauriHits('x.ts', 'const tauri = 1; // @tauri-apps/api is not used here')).toEqual([]);
  });
});

describe('line limit', () => {
  it('passes at exactly 350 lines and fails at 351', () => {
    expect(limitHits('x.ts', 'x\n'.repeat(350))).toEqual([]);
    expect(limitHits('x.ts', 'x\n'.repeat(351))).toEqual(['x.ts (351 lines)']);
  });

  it('counts a file without a trailing newline the same way', () => {
    expect(limitHits('x.ts', 'x\n'.repeat(349) + 'x')).toEqual([]);
    expect(limitHits('x.ts', 'x\n'.repeat(350) + 'x')).toEqual(['x.ts (351 lines)']);
  });
});
