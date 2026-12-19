// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { highlight, MAX_HIGHLIGHT_LINES } from './highlight';

describe('highlight', () => {
  it('highlights each of the ten languages the jobs need', async () => {
    const samples: Record<string, string> = {
      python: 'def f(x):\n    return x',
      rust: 'fn main() {}',
      typescript: 'const a: number = 1;',
      javascript: 'const a = 1;',
      bash: 'echo "hi"',
      json: '{"a": 1}',
      toml: 'a = 1',
      yaml: 'a: 1',
      latex: '\\section{A}',
      csharp: 'class A {}',
    };
    for (const [lang, code] of Object.entries(samples)) {
      const html = await highlight(lang, code);
      expect(html, lang).toContain('<span');
    }
  });

  it('leaves a language it does not know as plain text', async () => {
    expect(await highlight('cobol', 'DISPLAY "HI".')).toBeNull();
  });

  it('leaves a block longer than the cap as plain text', async () => {
    const long = Array.from({ length: MAX_HIGHLIGHT_LINES + 1 }, () => 'x = 1').join('\n');
    expect(await highlight('python', long)).toBeNull();
    const at = Array.from({ length: MAX_HIGHLIGHT_LINES }, () => 'x = 1').join('\n');
    expect(await highlight('python', at)).toContain('<span');
  });
});
