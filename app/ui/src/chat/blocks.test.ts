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
    expect(openMath('Here:\n\n$$\nx^2')).toEqual({ before: 'Here:\n\n', source: '$$\nx^2' });
    expect(openMath('Here:\n\n\\[ a = b +')).toEqual({ before: 'Here:\n\n', source: '\\[ a = b +' });
  });

  it('a formula that has closed is not open', () => {
    expect(openMath('$$\nx^2\n$$\n')).toBeNull();
    expect(openMath('\\[ a \\]')).toBeNull();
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
