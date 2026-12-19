// @vitest-environment jsdom
import './popoverShim';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ModelPill } from './ModelPill';
import { MODELS } from './fakeApi';

afterEach(cleanup);

function pill(over: Partial<Parameters<typeof ModelPill>[0]> = {}) {
  const props = {
    models: MODELS,
    current: 'qwen38-27b',
    running: false,
    budget: null,
    canSetBudget: true,
    checks: {},
    onOpen: vi.fn(),
    onChoose: vi.fn(),
    onBudget: vi.fn(),
    ...over,
  };
  render(<ModelPill {...props} />);
  return props;
}

describe('ModelPill', () => {
  it('shows the model, with the thinking budget only when one is chosen', () => {
    pill({ budget: 512 });
    expect(screen.getByRole('button', { name: /qwen38-27b · think 512/ })).toBeTruthy();
  });

  it('shows just the name at the default budget', () => {
    pill();
    expect(screen.getByRole('button', { name: 'qwen38-27b' })).toBeTruthy();
  });

  it('opens the list, and reports the open so every model can be checked', () => {
    const props = pill();
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b' }));
    expect(props.onOpen).toHaveBeenCalledTimes(1);
  });

  it('says whether each model answers, in its own line', () => {
    pill({
      checks: {
        'qwen38-27b': { status: 'done', answers: true, detail: 'Answers.' },
        claude: { status: 'done', answers: false, detail: 'No key in the environment.' },
      },
    });
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b' }));
    const ok = screen.getByRole('menuitemradio', { name: /qwen38-27b/ });
    const no = screen.getByRole('menuitemradio', { name: /claude/ });
    expect(ok.getAttribute('aria-checked')).toBe('true');
    expect(ok.querySelector('[data-dot]')?.getAttribute('data-dot')).toBe('ok');
    expect(ok.textContent).toContain('Answers.');
    expect(no.querySelector('[data-dot]')?.getAttribute('data-dot')).toBe('no');
    expect(no.textContent).toContain('No key in the environment.');
  });

  it('a model not checked yet is idle, and one being checked says so', () => {
    pill({ checks: { claude: { status: 'checking' } } });
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b' }));
    expect(screen.getByRole('menuitemradio', { name: /qwen38-27b/ }).querySelector('[data-dot]')?.getAttribute('data-dot')).toBe('idle');
    const checking = screen.getByRole('menuitemradio', { name: /claude/ });
    expect(checking.textContent).toContain('Checking');
  });

  it('choosing a model reports it', () => {
    const props = pill();
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b' }));
    fireEvent.click(screen.getByRole('menuitemradio', { name: /claude/ }));
    expect(props.onChoose).toHaveBeenCalledWith('claude');
  });

  it('offers 0, 128, 512 and Default for a model that sets its budget', () => {
    const props = pill({ budget: 128 });
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b · think 128' }));
    fireEvent.click(screen.getByRole('menuitemradio', { name: '512' }));
    expect(props.onBudget).toHaveBeenCalledWith(512);
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b · think 128' }));
    fireEvent.click(screen.getByRole('menuitemradio', { name: 'Default' }));
    expect(props.onBudget).toHaveBeenCalledWith(null);
    fireEvent.click(screen.getByRole('button', { name: 'qwen38-27b · think 128' }));
    expect(screen.getByRole('menuitemradio', { name: '0' })).toBeTruthy();
    expect(screen.getByRole('menuitemradio', { name: '128' }).getAttribute('aria-checked')).toBe('true');
  });

  it('leaves the thinking choice out for a model that cannot set it', () => {
    pill({ current: 'claude', canSetBudget: false });
    fireEvent.click(screen.getByRole('button', { name: 'claude' }));
    expect(screen.queryByRole('menuitemradio', { name: '512' })).toBeNull();
  });
});
