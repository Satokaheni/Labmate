// @vitest-environment jsdom
import './popoverShim';
import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { createRef } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FilePicker, type PickerHandle } from './FilePicker';

afterEach(cleanup);

const key = (k: string) => ({ key: k, preventDefault: vi.fn() });

function picker(over: Partial<Parameters<typeof FilePicker>[0]> = {}) {
  const ref = createRef<PickerHandle>();
  const props = {
    open: true,
    query: '',
    search: vi.fn(async () => ['src/lib.rs', 'src/main.rs']),
    focusList: false,
    onPick: vi.fn(),
    onClose: vi.fn(),
    ...over,
  };
  render(<FilePicker ref={ref} {...props} />);
  return { ref, props };
}

describe('FilePicker', () => {
  it('searches the workspace for the query and lists the files', async () => {
    const { props } = picker({ query: 'main' });
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(2));
    expect(props.search).toHaveBeenLastCalledWith('main');
  });

  it('moves with the arrow keys and picks the highlighted file on Enter', async () => {
    const { ref, props } = picker();
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(2));
    let handled = false;
    act(() => {
      handled = ref.current?.key(key('ArrowDown')) ?? false;
    });
    expect(handled).toBe(true);
    expect(screen.getAllByRole('option')[1].getAttribute('aria-selected')).toBe('true');
    act(() => {
      ref.current?.key(key('Enter'));
    });
    expect(props.onPick).toHaveBeenCalledWith('src/main.rs');
  });

  it('Escape closes it and is handled', async () => {
    const { ref, props } = picker();
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(2));
    expect(ref.current?.key(key('Escape'))).toBe(true);
    expect(props.onClose).toHaveBeenCalledTimes(1);
  });

  it('leaves Enter to the box when nothing matches', async () => {
    const { ref } = picker({ search: vi.fn(async () => []) });
    await waitFor(() => expect(screen.queryByRole('option')).toBeNull());
    expect(ref.current?.key(key('Enter'))).toBe(false);
  });
});

describe('a name with an unusual space', () => {
  const shot = 'Screenshot 2026-12-19 at 8.41.02\u202FPM.png';
  it('is shown with a plain space and inserted as it is', async () => {
    const { props } = picker({ search: vi.fn(async () => [shot]) });
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(1));
    expect(screen.getByRole('option').textContent).toBe('Screenshot 2026-12-19 at 8.41.02 PM.png');
    expect(screen.getByRole('option').getAttribute('aria-disabled')).toBeNull();
    screen.getByRole('option').click();
    expect(props.onPick).toHaveBeenCalledWith(shot);
  });

  it('a zero-width character or a bidi mark is still refused, and shown as a mark', async () => {
    const { props } = picker({ search: vi.fn(async () => ['a\u200Bb.png', 'c\u2066d.png']) });
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(2));
    screen.getAllByRole('option').forEach((o) => o.click());
    expect(props.onPick).not.toHaveBeenCalled();
    expect(screen.getAllByRole('option')[0].textContent).toBe('a⟨U+200B⟩b.png');
  });
});

describe('names that cannot be read as they are', () => {
  it('shows hidden characters as marks and does not insert such a name or one with a quote', async () => {
    const names = ['evil\u202Egpj.txt', 'say "hi".txt', 'fine.txt'];
    const { ref, props } = picker({ search: vi.fn(async () => names) });
    await waitFor(() => expect(screen.getAllByRole('option').length).toBe(3));
    expect(screen.getAllByRole('option')[0].textContent).toBe('evil⟨U+202E⟩gpj.txt');
    screen.getAllByRole('option')[0].click();
    screen.getAllByRole('option')[1].click();
    expect(props.onPick).not.toHaveBeenCalled();
    act(() => void ref.current!.key({ key: 'Enter', preventDefault: vi.fn() } as never));
    expect(props.onPick).not.toHaveBeenCalled();
    screen.getAllByRole('option')[2].click();
    expect(props.onPick).toHaveBeenCalledWith('fine.txt');
  });
});
