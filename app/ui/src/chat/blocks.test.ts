import { describe, expect, it } from 'vitest';
import { splitBlocks } from './blocks';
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
