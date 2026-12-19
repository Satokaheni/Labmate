// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { cachedHighlight, highlight, MAX_HIGHLIGHT_LINES } from './highlight';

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

  it('colours the short names models write, whatever the case', async () => {
    expect(await highlight('py', 'a = 1')).not.toBeNull();
    expect(await highlight('Python', 'a = 1')).not.toBeNull();
    expect(await highlight('sh', 'echo hi')).not.toBeNull();
    expect(await highlight('rs', 'fn main() {}')).not.toBeNull();
  });

  it('leaves a block with one very long line plain', async () => {
    expect(await highlight('json', 'x'.repeat(5001))).toBeNull();
  });

  it('leaves a block with more characters than the cap plain, though no line is over the cap', async () => {
    const big = Array.from({ length: 50 }, () => 'x'.repeat(2500)).join('\n');
    expect(await highlight('python', big)).toBeNull();
  });

  it('keeps at most 200 highlighted blocks', async () => {
    await highlight('python', 'first = 0');
    for (let i = 1; i <= 200; i++) await highlight('python', `value = ${i}`);
    expect(cachedHighlight('python', 'first = 0')).toBeUndefined();
    expect(cachedHighlight('python', 'value = 200')).toBeDefined();
  });
});
