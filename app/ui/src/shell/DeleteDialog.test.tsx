// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DeleteDialog } from './DeleteDialog';

afterEach(cleanup);

describe('the delete dialog', () => {
  it('asks in the app\'s own words, naming the chat and saying it is final', () => {
    render(<DeleteDialog title="Fix average()" onDelete={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByText('Delete "Fix average()"? Its messages and trace are removed for good.')).toBeTruthy();
  });

  it('Cancel closes without deleting', () => {
    const onDelete = vi.fn();
    const onClose = vi.fn();
    render(<DeleteDialog title="x" onDelete={onDelete} onClose={onClose} />);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onDelete).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalled();
  });

  it('Delete deletes, then closes', async () => {
    const onDelete = vi.fn(async () => {});
    const onClose = vi.fn();
    render(<DeleteDialog title="x" onDelete={onDelete} onClose={onClose} />);
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onDelete).toHaveBeenCalledTimes(1);
  });

  it('a delete the store refuses shows its sentence and stays open', async () => {
    const onClose = vi.fn();
    const refusal = "This chat has a run or a send in flight, so it can't be deleted yet.";
    render(<DeleteDialog title="x" onDelete={async () => Promise.reject(new Error(refusal))} onClose={onClose} />);
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText(refusal)).toBeTruthy();
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe('a title with hidden characters', () => {
  it('is asked about as it can be read', async () => {
    const { render, screen } = await import('@testing-library/react');
    render(<DeleteDialog title={'a\u202Eb'} onDelete={async () => {}} onClose={() => {}} />);
    expect(screen.getByText(/Delete "a⟨U\+202E⟩b"\?/)).toBeTruthy();
  });
});

describe('Cancel during a delete', () => {
  it('is off while the delete is on its way', async () => {
    render(<DeleteDialog title="x" onDelete={() => new Promise(() => {})} onClose={() => {}} />);
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect((screen.getByRole('button', { name: 'Cancel' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('Esc does not close the question while the delete is on its way', () => {
    const onClose = vi.fn();
    render(<DeleteDialog title="x" onDelete={() => new Promise(() => {})} onClose={onClose} />);
    const dialog = document.querySelector('dialog') as HTMLDialogElement;
    expect(fireEvent(dialog, new Event('cancel', { cancelable: true }))).toBe(true);
    expect(onClose).toHaveBeenCalledTimes(1);
    onClose.mockClear();
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(fireEvent(dialog, new Event('cancel', { cancelable: true }))).toBe(false);
    expect(onClose).not.toHaveBeenCalled();
  });
});
