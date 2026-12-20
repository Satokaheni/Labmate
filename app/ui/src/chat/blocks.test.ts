import { describe, expect, it } from 'vitest';
import { holdBack, openFence, openMath, splitBlocks } from './blocks';
import { fixture } from '../state/testing';

describe('splitBlocks', () => {
  it('a tilde fence with a blank line inside is one block', () => {
    const { done, tail } = splitBlocks('~~~python\na\n\nb\n~~~\n\nafter\n');
    expect(done).toHaveLength(1);
    expect(done[0].startsWith('~~~python')).toBe(true);
    expect(tail).toBe('after\n');
  });

  it('dollars inside inline code do not open a maths block', () => {
    const { done, tail } = splitBlocks('In bash `$$` is the PID.\n\nNext para\n');
    expect(done).toEqual(['In bash `$$` is the PID.\n\n']);
    expect(tail).toBe('Next para\n');
  });

  it('blocks_split_on_blank_lines', () => {
    expect(splitBlocks('a\n\nb\n\nc')).toEqual({ done: ['a\n\n', 'b\n\n'], tail: 'c' });
  });
  it('fence_with_blank_lines_is_one_block', () => {
    const md = 'x\n\n```py\na\n\nb\n```\n\ny';
    const r = splitBlocks(md);
    expect(r.done).toEqual(['x\n\n', '```py\na\n\nb\n```\n\n']);
    expect(r.tail).toBe('y');
  });
  it('math_block_with_blank_lines_is_one_block', () => {
    const md = 'x\n\n$$\na\n\nb\n$$\n\ny';
    const r = splitBlocks(md);
    expect(r.done).toEqual(['x\n\n', '$$\na\n\nb\n$$\n\n']);
    expect(r.tail).toBe('y');
  });
  it('unclosed_fence_is_tail', () => {
    const r = splitBlocks('x\n\n```rust\nfn a() {\n\n');
    expect(r.done).toEqual(['x\n\n']);
    expect(r.tail.startsWith('```rust')).toBe(true);
  });
  it('round_trip', () => {
    const ended = fixture('stream').find((e) => e.event.type === 'ended')!.event;
    const md = ended.type === 'ended' ? ended.answer : '';
    const r = splitBlocks(md);
    expect(r.done.join('') + r.tail).toBe(md);
    expect(r.done.length).toBeGreaterThan(2);
  });
});

describe('fences and open formulas while streaming', () => {
  it('a four-backtick fence is closed only by four backticks, not by an inner three', () => {
    const open = openFence('````md\n```python\nx = 1\n');
    expect(open?.lang).toBe('md');
    expect(open?.code).toBe('```python\nx = 1');
  });

  it('a line of inline code in triple backticks is text, not the start of a fence', () => {
    expect(openFence('```x``` is inline\n')).toBeNull();
    expect(splitBlocks('```x``` is inline\n\nNext.\n').done).toHaveLength(1);
  });

  it('splitting and the open fence agree: "```python" after a fence does not close it', () => {
    const text = '```python\nx = 1\n```python\n';
    expect(openFence(text)).not.toBeNull();
    expect(splitBlocks(text + '\nmore').done).toEqual([]);
  });

  it('an open display formula starts at its line, with the text before it kept apart', () => {
    expect(openMath('Here:\n\n$$\nx^2')).toEqual({ before: 'Here:\n\n', source: '$$\nx^2', after: '' });
    expect(openMath('Here:\n\n\\[ a = b +')).toEqual({ before: 'Here:\n\n', source: '\\[ a = b +', after: '' });
  });

  it('an open \\[ is source only up to the next blank line', () => {
    expect(openMath('\\[ x\n\nA paragraph.')).toEqual({ before: '', source: '\\[ x\n', after: '\nA paragraph.' });
  });

  it('an open \\[ is source only up to the next list item', () => {
    expect(openMath('\\[ x\n- y\n- z')).toEqual({ before: '', source: '\\[ x\n', after: '- y\n- z' });
  });

  it('the blank line or the item that comes first ends it, in a list item too', () => {
    expect(openMath('- \\[ a = b\n\n- **second**\n\n- third')).toEqual({
      before: '',
      source: '- \\[ a = b\n',
      after: '\n- **second**\n\n- third',
    });
  });

  it('a formula that has closed is not open', () => {
    expect(openMath('$$\nx^2\n$$\n')).toBeNull();
    expect(openMath('\\[ a \\]')).toBeNull();
  });

  it('a mark in the middle of a line opens no formula: only a mark that starts the line does', () => {
    expect(openMath('A long line that cites \\[1 and goes on')).toBeNull();
    expect(openMath('We get $$a = b')).toBeNull();
    expect(openMath('The PID is $$ in bash.')).toBeNull();
  });

  it('an indented block after a blank line stays with the list item it belongs to', () => {
    const { done, tail } = splitBlocks('1. Run it:\n\n   ```python\n   x = 1\n   ```\n\n2. Next\n\nAfter the list.\n');
    expect(done).toEqual(['1. Run it:\n\n   ```python\n   x = 1\n   ```\n\n2. Next\n\n']);
    expect(tail).toBe('After the list.\n');
  });

  it('an indented line after a paragraph that is not a list item starts a block of its own', () => {
    expect(splitBlocks('Text\n\n  more\n').done).toEqual(['Text\n\n']);
  });

  it('a list that follows its intro line stays one block, wherever in the block it starts', () => {
    const md = 'Here are the steps:\n1. First:\n\n    ```bash\n    ls\n    ```\n\n2. Second\n\nDone.\n';
    const { done, tail } = splitBlocks(md);
    expect(done).toEqual(['Here are the steps:\n1. First:\n\n    ```bash\n    ls\n    ```\n\n2. Second\n\n']);
    expect(tail).toBe('Done.\n');
  });

  it('a list item inside a fence does not make the block a list', () => {
    expect(splitBlocks('```\n- a\n```\n\n  more\n').done).toEqual(['```\n- a\n```\n\n']);
  });

  it('a line that is only a number or a bullet so far is part of the list', () => {
    expect(splitBlocks('1. one\n\n2').done).toEqual([]);
    expect(splitBlocks('1. one\n\n2.').done).toEqual([]);
    expect(splitBlocks('- one\n\n-').done).toEqual([]);
    expect(splitBlocks('1. one\n\n2020 was good.').done).toEqual(['1. one\n\n']);
  });

  it('a lone $$ in the middle of a line does not hold the answer together', () => {
    const { done, tail } = splitBlocks('The PID is $$ in bash.\n\nNext paragraph\n\nAnd more');
    expect(done).toEqual(['The PID is $$ in bash.\n\n', 'Next paragraph\n\n']);
    expect(tail).toBe('And more');
  });

  it('a mark after a list marker or a quote marker starts its line', () => {
    expect(openMath('- \\[ a +')?.source).toBe('- \\[ a +');
    expect(openMath('1. $$\nx')?.source).toBe('1. $$\nx');
    expect(openMath('> \\[ a +')?.source).toBe('> \\[ a +');
    expect(openMath('   $$')?.source).toBe('   $$');
  });

  it('an open fence says where its line starts', () => {
    expect(openFence('Here:\n\n```py\nx = 1')?.start).toBe(7);
    expect(openFence('1. Step\n\n   ```py\n   x')?.start).toBe(9);
  });

  it('dollars in inline code and in a fence open no formula', () => {
    expect(openMath('In bash `$$` is the PID.')).toBeNull();
    expect(openMath('```\n$$\n```\n')).toBeNull();
  });

  it('a last line of only rule or heading characters is held back until more arrives', () => {
    expect(holdBack('The steps are:\n-')).toBe('The steps are:\n');
    expect(holdBack('The steps are:\n---')).toBe('The steps are:\n');
    expect(holdBack('Text\n\nMore')).toBe('Text\n\nMore');
    expect(holdBack('-')).toBe('');
  });
});
