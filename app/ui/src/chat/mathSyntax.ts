// Maths in the Markdown parser. remark-math reads `$$…$$`; this adds the rest, decided as the text is
// read, so text that is not maths goes through the normal rules untouched and nothing inside a formula
// is read as Markdown:
//   $…$     Pandoc's rule: no space after the opening dollar, none before the closing one, no digit after it.
//   \(…\)   always maths, within one paragraph.
//   \[…\]   display maths over several lines, in lists and quotes too; text when it holds only a number
//           or ordinary words (`\[1\]`, `\[TODO: rename user_id\]`).
//   $$…$$   on a line of its own is display maths (remark-math keeps the `$$` block over lines).
// The shape follows micromark-extension-math: tokens in `text` and `flow`, a lazy-line check per line.
// Types are the few parts of micromark these constructs touch.

type Code = number | null;
type State = (code: Code) => State | undefined;
interface Token {
  type: string;
}
interface Effects {
  enter(type: string): Token;
  exit(type: string): Token;
  consume(code: Code): void;
  attempt(construct: Construct, ok: State, nok: State): State;
}
interface Context {
  events: [string, Token][];
  interrupt?: boolean;
  parser: { lazy: Record<number, boolean> };
  now(): { line: number };
}
interface Construct {
  name: string;
  tokenize: (this: Context, effects: Effects, ok: State, nok: State) => State;
  previous?: (this: Context, code: Code) => boolean;
  concrete?: boolean;
  partial?: boolean;
}

const DOLLAR = 36;
const BACKSLASH = 92;
const LPAREN = 40;
const RPAREN = 41;
const LBRACKET = 91;
const RBRACKET = 93;

// Token names, read again by the tree half in remarkMaths.ts.
export const TEXT = 'labMathText';
export const FLOW = 'labMathFlow';
export const VALUE = 'labMathValue';
export const NEWLINE = 'labMathNewline';
const MARK = 'labMathMark';

const isEol = (c: Code) => c !== null && c < -2;
const isSpace = (c: Code) => c === 32 || c === -2 || c === -1;
const isDigit = (c: Code) => c !== null && c >= 48 && c <= 57;
const chr = (c: Code) => (c === null || c === -1 ? '' : isEol(c) ? '\n' : c === -2 ? '\t' : String.fromCharCode(c));

/**
 * Whether the inside of `\[…\]` is prose: only a number, or two or more ordinary words (three letters
 * or more, outside LaTeX commands and their braces). `\[1\]` and `\[TODO: rename user_id\]` are text.
 */
export function isProse(inside: string): boolean {
  const t = inside.trim();
  if (/^\d+([.,]\d+)?$/.test(t)) return true;
  const words = t.replace(/\\[A-Za-z]+(\{[^{}]*\})*/g, ' ').match(/[A-Za-z]{3,}/g) ?? [];
  return words.length >= 2;
}

/** `$…$` inside a paragraph. */
const dollarText: Construct = {
  name: TEXT,
  // Not right after another dollar, unless that one was escaped (as remark-math does).
  previous(code) {
    return code !== DOLLAR || this.events[this.events.length - 1][1].type === 'characterEscape';
  },
  tokenize(effects, ok, nok) {
    let last: Code = null;
    return start;

    function start(code: Code) {
      effects.enter(TEXT);
      effects.enter(MARK);
      effects.consume(code);
      return afterOpen;
    }
    function afterOpen(code: Code) {
      if (code === null || code === DOLLAR || isSpace(code) || isEol(code)) return nok(code);
      effects.exit(MARK);
      effects.enter(VALUE);
      return body(code);
    }
    function body(code: Code): State | undefined {
      if (code === null) return nok(code);
      if (code === DOLLAR) {
        // Pandoc: a dollar inside that cannot close ends the try, so `$2 … $n$` leaves `$n$` for later.
        if (isSpace(last) || isEol(last)) return nok(code);
        effects.exit(VALUE);
        effects.enter(MARK);
        effects.consume(code);
        return afterClose;
      }
      effects.consume(code);
      last = code;
      return code === BACKSLASH ? escaped : body;
    }
    function escaped(code: Code) {
      if (code === null) return nok(code);
      effects.consume(code);
      last = code;
      return body;
    }
    function afterClose(code: Code) {
      if (code === DOLLAR || isDigit(code)) return nok(code);
      effects.exit(MARK);
      effects.exit(TEXT);
      return ok(code);
    }
  },
};

/** `\(…\)` or `\[…\]` inside a paragraph. */
function backslashText(name: string, open: number, close: number, prose: boolean): Construct {
  return {
    name,
    tokenize(effects, ok, nok) {
      let source = '';
      let mark: Token;
      return start;

      function start(code: Code) {
        effects.enter(TEXT);
        effects.enter(MARK);
        effects.consume(code);
        return afterBackslash;
      }
      function afterBackslash(code: Code) {
        if (code !== open) return nok(code);
        effects.consume(code);
        effects.exit(MARK);
        return between;
      }
      function between(code: Code): State | undefined {
        if (code === null) return nok(code);
        if (code === BACKSLASH) {
          mark = effects.enter(MARK);
          effects.consume(code);
          return pair;
        }
        effects.enter(VALUE);
        return value(code);
      }
      function value(code: Code): State | undefined {
        if (code === null) return nok(code);
        if (code === BACKSLASH) {
          effects.exit(VALUE);
          return between(code);
        }
        effects.consume(code);
        source += chr(code);
        return value;
      }
      // After a backslash: the closing mark, or an escaped character that stays in the formula.
      function pair(code: Code) {
        if (code === null) return nok(code);
        if (code === close) {
          if (source.trim() === '' || (prose && isProse(source))) return nok(code);
          effects.consume(code);
          return done;
        }
        mark.type = VALUE;
        effects.consume(code);
        source += `\\${chr(code)}`;
        effects.exit(VALUE);
        return between;
      }
      function done(code: Code) {
        effects.exit(MARK);
        effects.exit(TEXT);
        return ok(code);
      }
    },
  };
}

/** A line that holds `\[` … `\]` (over lines) or `$$…$$` (on one line) and nothing else. */
function flowMath(name: string, dollars: boolean): Construct {
  return {
    name,
    concrete: true,
    tokenize(effects, ok, nok) {
      const self = this;
      let source = '';
      let mark: Token;
      let lineHasText = true;
      const nonLazy: Construct = {
        name: `${name}Continuation`,
        partial: true,
        tokenize(fx, fine, bad) {
          return (code: Code) => {
            if (code === null) return bad(code);
            fx.enter(NEWLINE);
            fx.consume(code);
            fx.exit(NEWLINE);
            return (next: Code) => (self.parser.lazy[self.now().line] ? bad(next) : fine(next));
          };
        },
      };
      return start;

      function start(code: Code) {
        effects.enter(FLOW);
        effects.enter(MARK);
        effects.consume(code);
        return dollars ? secondDollar : openBracket;
      }
      function openBracket(code: Code) {
        if (code !== LBRACKET) return nok(code);
        effects.consume(code);
        effects.exit(MARK);
        return between;
      }
      function secondDollar(code: Code) {
        if (code !== DOLLAR) return nok(code);
        effects.consume(code);
        return afterDollars;
      }
      function afterDollars(code: Code) {
        // `$$` then the end of the line is remark-math's block; `$$$` is not this.
        if (code === null || code === DOLLAR || isEol(code)) return nok(code);
        effects.exit(MARK);
        return between(code);
      }
      function between(code: Code): State | undefined {
        if (code === null) return nok(code);
        if (isEol(code)) {
          if (dollars || !lineHasText) return nok(code);
          // Asked only whether it ends a paragraph: the lines to come are not known yet.
          if (self.interrupt) {
            effects.exit(FLOW);
            return ok(code);
          }
          return effects.attempt(nonLazy, afterNewline, nok)(code);
        }
        if (code === BACKSLASH || (dollars && code === DOLLAR)) {
          mark = effects.enter(MARK);
          effects.consume(code);
          return code === DOLLAR ? secondClose : pair;
        }
        effects.enter(VALUE);
        return value(code);
      }
      function afterNewline(code: Code) {
        lineHasText = false;
        source += '\n';
        return between(code);
      }
      function value(code: Code): State | undefined {
        if (code === null || isEol(code)) {
          effects.exit(VALUE);
          return between(code);
        }
        if (code === BACKSLASH || (dollars && code === DOLLAR)) {
          effects.exit(VALUE);
          return between(code);
        }
        if (!isSpace(code)) lineHasText = true;
        effects.consume(code);
        source += chr(code);
        return value;
      }
      function secondClose(code: Code) {
        if (code === DOLLAR) {
          if (source.trim() === '') return nok(code);
          effects.consume(code);
          return closed;
        }
        mark.type = VALUE;
        effects.exit(VALUE);
        source += '$';
        lineHasText = true;
        return between(code);
      }
      function pair(code: Code) {
        if (code === null || isEol(code)) return nok(code);
        if (code === RBRACKET && !dollars) {
          if (source.trim() === '' || isProse(source)) return nok(code);
          effects.consume(code);
          return closed;
        }
        mark.type = VALUE;
        effects.consume(code);
        source += `\\${chr(code)}`;
        lineHasText = true;
        effects.exit(VALUE);
        return between;
      }
      // Only blanks may follow the closing mark on its line.
      function closed(code: Code): State | undefined {
        effects.exit(MARK);
        return trailing(code);
      }
      function trailing(code: Code): State | undefined {
        if (isSpace(code)) {
          effects.enter('whitespace');
          return blanks(code);
        }
        return end(code);
      }
      function blanks(code: Code): State | undefined {
        if (isSpace(code)) {
          effects.consume(code);
          return blanks;
        }
        effects.exit('whitespace');
        return end(code);
      }
      function end(code: Code) {
        if (code !== null && !isEol(code)) return nok(code);
        effects.exit(FLOW);
        return ok(code);
      }
    },
  };
}

/** The extension for micromark: add after remark-math, so these are tried first. */
export const mathSyntax = {
  flow: {
    [BACKSLASH]: flowMath('labMathBracketFlow', false),
    [DOLLAR]: flowMath('labMathDollarFlow', true),
  },
  text: {
    [BACKSLASH]: [backslashText('labMathParen', LPAREN, RPAREN, false), backslashText('labMathBracket', LBRACKET, RBRACKET, true)],
    [DOLLAR]: dollarText,
  },
};
