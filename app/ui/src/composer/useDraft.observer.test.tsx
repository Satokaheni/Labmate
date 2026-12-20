// @vitest-environment jsdom
// The box measures itself again when its own width changes (the sidebar dragged, the approval card
// gone), not only when the window does. jsdom has no layout, so the observer is a stub; WebKit checks the rest.
import { act, cleanup, render } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useDraft } from './useDraft';
import { createStore } from '../state/store';
import { fakeApi } from './fakeApi';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function Box() {
  const d = useDraft('k', '', createStore(fakeApi()));
  return <textarea ref={d.textRef} aria-label="box" />;
}

describe('the box and its own width', () => {
  it('is measured when its width changes from none to something, and not while it is none', () => {
    const seen: ResizeObserverCallback[] = [];
    vi.stubGlobal('ResizeObserver', class { constructor(cb: ResizeObserverCallback) { seen.push(cb); } observe() {} disconnect() {} unobserve() {} });
    const { getByLabelText } = render(<Box />);
    const el = getByLabelText('box') as HTMLTextAreaElement;
    let width = 0;
    Object.defineProperty(el, 'clientWidth', { get: () => width });
    Object.defineProperty(el, 'scrollHeight', { get: () => 77, configurable: true });
    el.style.height = '10px';
    act(() => seen[0]([], {} as ResizeObserver));
    expect(el.style.height).toBe('10px');
    width = 300;
    act(() => seen[0]([], {} as ResizeObserver));
    expect(el.style.height).toBe('77px');
  });
});
