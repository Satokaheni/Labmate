// @vitest-environment jsdom
import { act, cleanup, render } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { Mark } from './Mark';

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it('stops and starts the orbit as the reduced-motion setting changes while it is on screen', () => {
  let reduced = false;
  const listeners = new Set<() => void>();
  vi.stubGlobal('matchMedia', () => ({
    get matches() {
      return reduced;
    },
    addEventListener: (_: string, l: () => void) => listeners.add(l),
    removeEventListener: (_: string, l: () => void) => listeners.delete(l),
  }));
  const { container } = render(<Mark size={20} spinning />);
  expect(container.querySelector('animateMotion')).not.toBeNull();
  act(() => {
    reduced = true;
    listeners.forEach((l) => l());
  });
  expect(container.querySelector('animateMotion')).toBeNull();
  act(() => {
    reduced = false;
    listeners.forEach((l) => l());
  });
  expect(container.querySelector('animateMotion')).not.toBeNull();
});
