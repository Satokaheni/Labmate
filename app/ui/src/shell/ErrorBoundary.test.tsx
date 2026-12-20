// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useState } from 'react';
import { ErrorBoundary } from './ErrorBoundary';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function Broken(): never {
  throw new Error('turn 3 has no steps');
}

describe('the chat column\'s boundary', () => {
  it('a broken chat shows the sentence and the error text', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    render(
      <ErrorBoundary resetKey="a">
        <Broken />
      </ErrorBoundary>,
    );
    expect(screen.getByText("This chat couldn't be drawn")).toBeTruthy();
    expect(screen.getByText('turn 3 has no steps')).toBeTruthy();
  });

  it('a new chat clears it', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    function Host() {
      const [key, setKey] = useState('a');
      return (
        <>
          <button onClick={() => setKey('b')}>other</button>
          <ErrorBoundary resetKey={key}>{key === 'a' ? <Broken /> : <p>fine</p>}</ErrorBoundary>
        </>
      );
    }
    render(<Host />);
    expect(screen.getByText("This chat couldn't be drawn")).toBeTruthy();
    fireEvent.click(screen.getByText('other'));
    expect(screen.getByText('fine')).toBeTruthy();
  });
});
