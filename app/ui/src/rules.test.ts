import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

// Scans the app's own source. Paths are relative to app/.
const APP = fileURLToPath(new URL('../..', import.meta.url));
const ROOTS = ['ui/src', 'src-tauri/src'].map((r) => join(APP, r));
const TOKENS = join(APP, 'ui/src/styles/tokens.css');

// CSS named colours. `transparent`, `currentColor` and `inherit` are not listed.
const NAMED = `aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue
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
whitesmoke yellow yellowgreen`
  .split(/\s+/)
  .join('|');

const HEX = /#[0-9a-fA-F]{3,8}\b/;
const FUNCTION = /\b(?:rgba?|hsla?)\(/i;
const NAMED_IN_CSS = new RegExp(`:\\s*(?:[^;{}]*\\s)?(?:${NAMED})(?![\\w-])`, 'i');
const NAMED_IN_TSX = new RegExp(`[:=]\\s*\\{?\\s*['"\`]\\s*(?:${NAMED})\\s*['"\`]`, 'i');
const TAURI_IMPORT = /(?:from\s+|import\s*\(\s*|require\s*\(\s*)['"`]@tauri-apps\//;

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

function isTest(path: string): boolean {
  return /\.test\.tsx?$/.test(path);
}

function isExcludedFromLimit(path: string): boolean {
  const rel = relative(APP, path).split(sep);
  return isTest(path) || rel.includes('bindings') || rel.includes('fixtures');
}

function colourHits(path: string, text: string): string[] {
  const hits: string[] = [];
  text.split('\n').forEach((line, i) => {
    const where = `${path}:${i + 1}`;
    if (HEX.test(line) || FUNCTION.test(line)) hits.push(where);
    if (path.endsWith('.css') && NAMED_IN_CSS.test(line)) hits.push(where);
    if (path.endsWith('.tsx') && NAMED_IN_TSX.test(line)) hits.push(where);
  });
  return hits;
}

function tauriHits(path: string, text: string): string[] {
  return text
    .split('\n')
    .filter((line) => TAURI_IMPORT.test(line))
    .map((_, i) => `${path}:${i + 1}`);
}

const ALL_SOURCE = ROOTS.flatMap(walk).filter((p) => /\.(ts|tsx|css|rs)$/.test(p));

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
    const long = ALL_SOURCE.filter((p) => !isExcludedFromLimit(p))
      .map((p) => ({ p, n: readFileSync(p, 'utf8').split('\n').length }))
      .filter((f) => f.n > 350)
      .map((f) => `${relative(APP, f.p)} (${f.n})`);
    expect(long).toEqual([]);
  });

  it('the_scanner_catches_planted_colours_and_ignores_allowed_words', () => {
    // Built at runtime so this file does not contain the colours it looks for.
    const hex = ['#', 'ff00aa'].join('');
    const fn = ['rg', 'b(1, 2, 3)'].join('');
    const name = 'red';
    expect(colourHits('x.ts', `const c = '${hex}';`)).toHaveLength(1);
    expect(colourHits('x.css', `.a { color: ${fn}; }`)).toHaveLength(1);
    expect(colourHits('x.css', `.a { color: ${name}; }`)).toHaveLength(1);
    expect(colourHits('x.tsx', `<i style={{ color: '${name}' }} />`)).toHaveLength(1);
    expect(colourHits('x.css', '.a { color: transparent; fill: currentColor; }')).toEqual([]);
    expect(colourHits('x.tsx', '<p>red text, in a comment</p>')).toEqual([]);
  });

  it('the_scanner_catches_a_planted_tauri_import', () => {
    const line = ['import { invoke } from "', '@tauri-apps/api/core"'].join('');
    expect(tauriHits('x.ts', line)).toHaveLength(1);
    expect(tauriHits('x.ts', 'const tauri = 1;')).toEqual([]);
  });
});
