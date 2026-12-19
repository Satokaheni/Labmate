// Source checks for app/. TS and TSX are parsed with Vite's parser, so string
// literals, template text, regexes, JSX text and comments stay apart. CSS is
// scanned by declaration after comments and quoted strings are removed.
import { parseSync } from 'vite';
import { extname } from 'node:path';

type Lang = 'ts' | 'css' | 'rs';

export function langOf(path: string): Lang {
  const ext = extname(path);
  return ext === '.css' ? 'css' : ext === '.rs' ? 'rs' : 'ts';
}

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
const NAMED_SET = new Set(NAMED_LIST.split(/\s+/));
const NAMED_WORD_RE = new RegExp(`(?<![\\w-])(?:${[...NAMED_SET].join('|')})(?![\\w-])`, 'i');

// A hex colour: # and hex digits. Not after a word, &, ., # or -, so
// `&#8217;` and `this.#add` are not hits. The length is checked by the caller.
const HEX_RE = /(?<![\w&.#-])#([0-9a-fA-F]+)(?![\w-])/g;
const FUNC_RE = /(?<![\w-])(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(/i;
const FUNC_START_RE = /^(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(/i;
// `url(#fade)` names an SVG reference, not a colour.
const URL_RE = /url\([^)]*\)/gi;
// Props, attributes and members whose value is a style, matched by name.
const STYLE_KEY_RE = /colou?r|background|border|outline|fill|stroke|shadow|gradient|caret|accent|decoration/i;
const CSS_DECL_RE = /([\w-]+)\s*:\s*([^;{}]+)[;}]/g;

const stripUrls = (text: string) => text.replace(URL_RE, ' ');

function isWholeColour(t: string): boolean {
  if (/^#[0-9a-fA-F]+$/.test(t) && [3, 4, 6, 8].includes(t.length - 1)) return true;
  return NAMED_SET.has(t.toLowerCase()) || FUNC_START_RE.test(t);
}

// A 6- or 8-digit hex or a colour function is a hit anywhere in the text.
// A 3- or 4-digit hex or a colour name is a hit when the whole string is that
// colour, or when the text is under a style key (`style` is true there).
function stringIsColour(raw: string, style: boolean): boolean {
  const text = stripUrls(raw);
  for (const m of text.matchAll(HEX_RE)) {
    if (m[1].length === 6 || m[1].length === 8) return true;
  }
  if (FUNC_RE.test(text) || isWholeColour(text.trim())) return true;
  if (!style) return false;
  for (const m of text.matchAll(HEX_RE)) {
    if (m[1].length === 3 || m[1].length === 4) return true;
  }
  return NAMED_WORD_RE.test(text);
}

interface Node {
  type: string;
  start: number;
  end: number;
  [key: string]: unknown;
}

interface Walk {
  colours: number[]; // offsets of colour hits
  imports: { source: string; start: number }[];
}

const isNode = (v: unknown): v is Node =>
  typeof v === 'object' && v !== null && typeof (v as Node).type === 'string';

function nameOf(key: unknown): string | null {
  if (!isNode(key)) return null;
  if (key.type === 'Identifier') return String(key.name);
  if (key.type === 'Literal' && typeof key.value === 'string') return key.value;
  return null;
}

function visitChildren(node: Node, style: boolean, out: Walk): void {
  for (const k of Object.keys(node)) {
    if (k === 'start' || k === 'end' || k === 'loc' || k === 'range' || k === 'parent') continue;
    const v = node[k];
    for (const child of Array.isArray(v) ? v : [v]) {
      if (isNode(child)) visit(child, style, out);
    }
  }
}

function visit(node: Node, style: boolean, out: Walk): void {
  switch (node.type) {
    case 'Literal':
      if (typeof node.value === 'string' && stringIsColour(node.value, style)) out.colours.push(node.start);
      return;
    case 'TemplateElement': {
      const v = node.value as { cooked?: string | null; raw: string };
      if (stringIsColour(v.cooked ?? v.raw, style)) out.colours.push(node.start);
      return;
    }
    case 'ImportDeclaration':
    case 'ExportAllDeclaration':
      out.imports.push({ source: String((node.source as Node).value), start: node.start });
      return;
    case 'ExportNamedDeclaration':
      if (isNode(node.source)) out.imports.push({ source: String(node.source.value), start: node.start });
      if (isNode(node.declaration)) visit(node.declaration, style, out);
      return;
    case 'ImportExpression':
      if (isNode(node.source) && node.source.type === 'Literal') {
        out.imports.push({ source: String(node.source.value), start: node.start });
      }
      visitChildren(node, style, out);
      return;
    case 'CallExpression': {
      const callee = node.callee;
      const arg = Array.isArray(node.arguments) ? node.arguments[0] : undefined;
      if (isNode(callee) && callee.type === 'Identifier' && callee.name === 'require' && isNode(arg) && arg.type === 'Literal') {
        out.imports.push({ source: String(arg.value), start: node.start });
      }
      visitChildren(node, style, out);
      return;
    }
    case 'Property': {
      const name = nameOf(node.key);
      const styleHere = style || (name !== null && STYLE_KEY_RE.test(name));
      if (isNode(node.value)) visit(node.value, styleHere, out);
      return;
    }
    case 'JSXAttribute': {
      const name = isNode(node.name) ? String(node.name.name) : '';
      const styleHere = style || STYLE_KEY_RE.test(name);
      if (isNode(node.value)) visit(node.value, styleHere, out);
      return;
    }
    case 'AssignmentExpression': {
      const left = node.left;
      const member = isNode(left) && left.type === 'MemberExpression' && !left.computed ? nameOf(left.property) : null;
      if (isNode(left)) visit(left, style, out);
      if (isNode(node.right)) visit(node.right, style || (member !== null && STYLE_KEY_RE.test(member)), out);
      return;
    }
    default:
      visitChildren(node, style, out);
  }
}

// Parses a TS or TSX file. A file that does not parse throws, naming the file.
function parseOrThrow(path: string, text: string): Node {
  const { program, errors } = parseSync(path, text);
  if (errors.length > 0) {
    const first = errors[0] as { message?: string };
    throw new Error(`${path} does not parse: ${first.message ?? String(errors[0])}`);
  }
  return program as unknown as Node;
}

function walkTs(path: string, text: string): Walk {
  const out: Walk = { colours: [], imports: [] };
  visit(parseOrThrow(path, text), false, out);
  return out;
}

const lineAt = (text: string, offset: number) => text.slice(0, offset).split('\n').length;

// Blanks comments and quoted strings, keeping newlines and length. Fails if one is left open.
function stripCss(path: string, text: string): string {
  let out = '';
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === '/' && text[i + 1] === '*') {
      const end = text.indexOf('*/', i + 2);
      if (end < 0) throw new Error(`${path}: unclosed comment at line ${lineAt(text, i)}`);
      out += text.slice(i, end + 2).replace(/[^\n]/g, ' ');
      i = end + 2;
    } else if (c === '"' || c === "'") {
      let j = i + 1;
      while (j < text.length && text[j] !== c && text[j] !== '\n') j += text[j] === '\\' ? 2 : 1;
      if (j >= text.length || text[j] !== c) throw new Error(`${path}: unclosed string at line ${lineAt(text, i)}`);
      out += text.slice(i, j + 1).replace(/[^\n]/g, ' ');
      i = j + 1;
    } else {
      out += c;
      i++;
    }
  }
  return out;
}

function cssHits(path: string, text: string): number[] {
  const stripped = stripCss(path, text);
  const hits: number[] = [];
  for (const m of stripped.matchAll(CSS_DECL_RE)) {
    const value = stripUrls(m[2]);
    const hex = [...value.matchAll(HEX_RE)].some((h) => [3, 4, 6, 8].includes(h[1].length));
    if (hex || FUNC_RE.test(value) || NAMED_WORD_RE.test(value)) hits.push(lineAt(stripped, m.index));
  }
  return hits;
}

// 1-based lines of colour hits. Rust is not checked for colours.
export function colourHits(path: string, text: string): number[] {
  const lang = langOf(path);
  if (lang === 'rs') return [];
  if (lang === 'css') return cssHits(path, text);
  const found = walkTs(path, text).colours.map((offset) => lineAt(text, offset));
  return [...new Set(found)].sort((a, b) => a - b);
}

// Module sources of every import, re-export, dynamic import() and require().
export function importHits(path: string, text: string): { source: string; line: number }[] {
  if (langOf(path) !== 'ts') return [];
  return walkTs(path, text).imports.map((i) => ({ source: i.source, line: lineAt(text, i.start) }));
}

// Counts lines the way an editor does: a trailing newline ends the last line.
export function lineCount(text: string): number {
  const lines = text.split('\n');
  return text.endsWith('\n') ? lines.length - 1 : lines.length;
}
