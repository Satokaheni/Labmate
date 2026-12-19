import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { colourHits, importHits, lineCount } from './rules/scan';

// Source rules for app/. Paths are relative to app/.
const APP = fileURLToPath(new URL('../..', import.meta.url));
const ROOTS = ['ui/src', 'src-tauri/src'].map((r) => join(APP, r));
const TOKENS = join(APP, 'ui/src/styles/tokens.css');
const LIMIT = 350;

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

function limitHits(path: string, text: string): string[] {
  const n = lineCount(text);
  return n > LIMIT ? [`${path} (${n} lines)`] : [];
}

const ALL_SOURCE = ROOTS.flatMap(walk).filter((p) => /\.(ts|tsx|css|rs)$/.test(p));
const COLOUR_SOURCE = ALL_SOURCE.filter((p) => !p.endsWith('.rs') && p !== TOKENS);
const TS_SOURCE = ALL_SOURCE.filter((p) => /\.tsx?$/.test(p));
const read = (p: string) => readFileSync(p, 'utf8');

// Planted samples below are written so this file never holds a whole colour
// string or a six-digit hex as a literal: the scanner would flag this file.
const cri = ['cri', 'mson'].join('');
const hexSix = ['#ff', '00aa'].join('');
const fn = (name: string, args: string) => `${name}(${args})`;

describe('rules on the app source', () => {
  it('no_colours_outside_tokens', () => {
    const hits = COLOUR_SOURCE.flatMap((p) => colourHits(p, read(p)).map((l) => `${relative(APP, p)}:${l}`));
    expect(hits).toEqual([]);
  });

  it('only_the_tauri_api_file_imports_tauri', () => {
    const api = join(APP, 'ui/src/api/tauri.ts');
    const hits = TS_SOURCE.filter((p) => !isTest(p) && p !== api).flatMap((p) =>
      importHits(p, read(p))
        .filter((i) => i.source.startsWith('@tauri-apps/'))
        .map((i) => `${relative(APP, p)}:${i.line}`),
    );
    expect(hits).toEqual([]);
  });

  it('every_ts_and_tsx_file_parses', () => {
    for (const p of TS_SOURCE) expect(() => colourHits(p, read(p))).not.toThrow();
  });

  it('no_file_is_over_350_lines', () => {
    const long = ALL_SOURCE.filter((p) => !isExcludedFromLimit(p)).flatMap((p) =>
      limitHits(relative(APP, p), read(p)),
    );
    expect(long).toEqual([]);
  });
});

describe('the six lines that once hid what followed', () => {
  const sixLines = [
    'const FENCE = /^```(\\w*)$/;',
    'const CODE = /`([^`]+)`/g;',
    "t.replace(/`/g, '');",
    'const g = /[/*]/;',
    '<p>Use ` here</p>;',
    '<p>src/* files</p>;',
  ];
  const violation = `const s = { co${'lor: '}'red' };`;
  it.each(sixLines)('still catches a colour after: %s', (line) => {
    expect(colourHits('x.tsx', `${line}\n${violation}`)).toEqual([2]);
  });
  it.each(sixLines)('still catches a tauri import after: %s', (line) => {
    expect(importHits('x.tsx', `${line}\nimport "@tauri-apps/api/core";`)).toEqual([
      { source: '@tauri-apps/api/core', line: 2 },
    ]);
  });
});

describe('colour scan: planted cases that must be hits', () => {
  it('flags a colour name in a TS style object and a bare constant', () => {
    expect(colourHits('x.ts', "const s = { co" + "lor: 'red' };")).toEqual([1]);
    expect(colourHits('x.ts', `const ERR = '${cri}';`)).toEqual([1]);
  });

  it('flags a compound value and a ternary in TSX style values', () => {
    expect(colourHits('x.tsx', "<i style={{ bor" + "der: '1px solid red' }} />")).toEqual([1]);
    expect(colourHits('x.tsx', "<i style={{ co" + "lor: ok ? 'green' : 'var(--err)' }} />")).toEqual([1]);
  });

  it('flags a JSX style attribute value written as a name', () => {
    expect(colourHits('x.tsx', `<path fill="${cri}" />`)).toEqual([1]);
  });

  it('flags a quoted style key, a member assignment and a value that spans lines', () => {
    expect(colourHits('x.ts', "const s = { 'border-top': '1px solid red' };")).toEqual([1]);
    expect(colourHits('x.ts', "el.style.border = 'red';")).toEqual([1]);
    expect(colourHits('x.ts', "const s = {\n  co" + "lor:\n    ok && 'red',\n};")).toEqual([3]);
  });

  it('flags a template under a style key, and a colour in a template under one', () => {
    expect(colourHits('x.ts', 'const s = { co' + 'lor: `${x} red`, };')).toEqual([1]);
  });

  it('flags a six-digit hex or a colour function anywhere in a string', () => {
    expect(colourHits('x.ts', `const t = 'Fix ${hexSix}';`)).toEqual([1]);
    expect(colourHits('x.ts', `const t = '${fn('rgba', '1, 2, 3, 0.5')} note';`)).toEqual([1]);
  });

  it('flags a three- or four-digit hex only under a style key', () => {
    expect(colourHits('x.tsx', "<i style={{ fi" + "ll: '#abc' }} />")).toEqual([1]);
    expect(colourHits('x.ts', "const t = '#abcd';")).toEqual([1]);
  });

  it('flags hex, oklch, lab, lch and hwb values in CSS and in style strings', () => {
    expect(colourHits('x.css', '.a { color: #ff' + '00aa; }')).toEqual([1]);
    expect(colourHits('x.css', `.a { color: ${fn('oklch', '0.7 0.1 200')}; }`)).toEqual([1]);
    expect(colourHits('x.css', `.a { color: ${fn('lab', '50% 40 60')}; }`)).toEqual([1]);
    expect(colourHits('x.css', `.a { color: ${fn('lch', '50% 40 60')}; }`)).toEqual([1]);
    expect(colourHits('x.css', `.a { color: ${fn('hwb', '0 0% 0%')}; }`)).toEqual([1]);
    expect(colourHits('x.tsx', `<i style={{ fi` + `ll: '${fn('oklch', '0.7 0.1 200')}' }} />`)).toEqual([1]);
  });

  it('flags a CSS gradient and a value that sits on the line after its property', () => {
    expect(colourHits('x.css', `.a { background: ${fn('linear-gradient', 'red,blue')}; }`)).toEqual([1]);
    expect(colourHits('x.css', '.a {\n  co' + 'lor:\n    red;\n}')).toEqual([2]);
  });

  it('reports the line of the hit, and one line once', () => {
    expect(colourHits('x.ts', 'const a = 1;\n\nconst s = { co' + "lor: 'red', fill: 'red' };")).toEqual([3]);
  });
});

describe('colour scan: innocent text that must not be hits', () => {
  it('ignores comments in TS and CSS', () => {
    expect(colourHits('x.ts', '// see issue #6880\nconst a = 1;')).toEqual([]);
    expect(colourHits('x.css', '/* Stopped: an orange dot, teal and #fff */ .a { }')).toEqual([]);
  });

  it('ignores entities, private members and issue numbers', () => {
    expect(colourHits('x.tsx', '<p>don&#8217;t</p>')).toEqual([]);
    expect(colourHits('x.ts', 'this.#add(item);')).toEqual([]);
    expect(colourHits('x.ts', "const label = 'Fix #123';")).toEqual([]);
  });

  it('ignores a colour word in visible text, a plain string, or a variable name', () => {
    expect(colourHits('x.tsx', '<h2>Red team notes</h2>')).toEqual([]);
    expect(colourHits('x.ts', "const title = 'Red team notes';")).toEqual([]);
    expect(colourHits('x.ts', "const outline = 'Red team notes';")).toEqual([]);
  });

  it('ignores url references, allowed keywords, and hex lengths that are not colours', () => {
    expect(colourHits('x.css', '.a { fill: url(#fade); stroke: url(#dad); }')).toEqual([]);
    expect(colourHits('x.tsx', "<i style={{ fi" + "ll: 'url(#fade)' }} />")).toEqual([]);
    expect(colourHits('x.css', '.a { color: transparent; fill: currentColor; }')).toEqual([]);
    expect(colourHits('x.ts', "const n = '#12345';")).toEqual([]);
  });

  it('ignores a regex, a backtick or a comment opener inside a regex', () => {
    expect(colourHits('x.ts', 'const g = /[/*]/;\nconst s = { co' + "lor: 'red' };")).toEqual([2]);
  });

  it('does not scan Rust for colours', () => {
    expect(colourHits('x.rs', "fn f() { let c = 'red'; }")).toEqual([]);
  });

  it('fails loudly on a file that does not parse, naming the file', () => {
    expect(() => colourHits('x.ts', 'const = ;')).toThrow(/x\.ts does not parse/);
  });

  it('fails loudly on an unclosed CSS comment or string', () => {
    expect(() => colourHits('x.css', '.a { } /* open')).toThrow(/x\.css: unclosed comment/);
    expect(() => colourHits('x.css', ".a { content: 'open }")).toThrow(/x\.css: unclosed string/);
  });
});

describe('tauri import scan', () => {
  it('flags a named import, a side-effect import, a re-export, a dynamic import and require', () => {
    const at = (line: string) => importHits('x.ts', line).map((i) => i.source);
    expect(at('import { invoke } from "@tauri-apps/api/core";')).toEqual(['@tauri-apps/api/core']);
    expect(at('import "@tauri-apps/api/core";')).toEqual(['@tauri-apps/api/core']);
    expect(at('export * from "@tauri-apps/api";')).toEqual(['@tauri-apps/api']);
    expect(at('const m = await import("@tauri-apps/api");')).toEqual(['@tauri-apps/api']);
    expect(at('const r = require("@tauri-apps/api");')).toEqual(['@tauri-apps/api']);
  });

  it('reports the right line and ignores words that only look like it', () => {
    expect(importHits('x.ts', '\n\nimport "@tauri-apps/api/core";')).toEqual([
      { source: '@tauri-apps/api/core', line: 3 },
    ]);
    expect(importHits('x.ts', 'const tauri = 1; // @tauri-apps/api is not used here')).toEqual([]);
    expect(importHits('x.ts', "const s = 'see @tauri-apps/api';")).toEqual([]);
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
