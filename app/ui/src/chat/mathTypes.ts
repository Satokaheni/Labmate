// The few parts of micromark the maths constructs touch, and the codes and token names they share.

export type Code = number | null;
export type State = (code: Code) => State | undefined;
export interface Token {
  type: string;
}
export interface Effects {
  enter(type: string): Token;
  exit(type: string): Token;
  consume(code: Code): void;
  attempt(construct: Construct, ok: State, nok: State): State;
}
export interface Context {
  events: [string, Token][];
  interrupt?: boolean;
  parser: { lazy: Record<number, boolean> };
  now(): { line: number };
}
export interface Construct {
  name: string;
  tokenize: (this: Context, effects: Effects, ok: State, nok: State) => State;
  previous?: (this: Context, code: Code) => boolean;
  concrete?: boolean;
  partial?: boolean;
}

export const DOLLAR = 36;
export const BACKSLASH = 92;
export const LPAREN = 40;
export const RPAREN = 41;
export const LBRACKET = 91;
export const RBRACKET = 93;

// Token names, read again by the tree half in remarkMaths.ts.
export const TEXT = 'labMathText';
export const FLOW = 'labMathFlow';
export const VALUE = 'labMathValue';
export const NEWLINE = 'labMathNewline';
export const MARK = 'labMathMark';

export const isEol = (c: Code) => c !== null && c < -2;
export const isSpace = (c: Code) => c === 32 || c === -2 || c === -1;
export const isDigit = (c: Code) => c !== null && c >= 48 && c <= 57;
export const chr = (c: Code) => (c === null || c === -1 ? '' : isEol(c) ? '\n' : c === -2 ? '\t' : String.fromCharCode(c));
