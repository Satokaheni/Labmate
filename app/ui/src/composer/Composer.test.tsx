// @vitest-environment jsdom
import './popoverShim';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from '../App';
import { boot, fakeApi, info } from './fakeApi';

afterEach(cleanup);

async function input(): Promise<HTMLTextAreaElement> {
  return (await screen.findByRole('textbox', { name: 'Message Labmate' })) as HTMLTextAreaElement;
}

function typeText(el: HTMLTextAreaElement, text: string) {
  el.value = text;
  fireEvent.input(el);
}

describe('keys in the box', () => {
  it('Enter sends the message; Shift+Enter adds a line and sends nothing', async () => {
    const api = fakeApi();
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'hello');
    fireEvent.keyDown(el, { key: 'Enter', shiftKey: true });
    expect(api.sendMessage).not.toHaveBeenCalled();
    fireEvent.keyDown(el, { key: 'Enter' });
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ goal: 'hello', workspace: '/work', mode: 'workspace-write' });
  });

  it('Enter while an input method is composing does nothing', async () => {
    const api = fakeApi();
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'かな');
    fireEvent.keyDown(el, { key: 'Enter', isComposing: true });
    fireEvent.keyDown(el, { key: 'Enter', keyCode: 229 });
    expect(api.sendMessage).not.toHaveBeenCalled();
  });

  it('a blank message never sends', async () => {
    const api = fakeApi();
    render(<App api={api} />);
    const el = await input();
    typeText(el, '   ');
    fireEvent.keyDown(el, { key: 'Enter' });
    expect(api.sendMessage).not.toHaveBeenCalled();
    expect(api.checkModel).not.toHaveBeenCalled();
  });

  it('Up in an empty box brings back the last message', async () => {
    const api = fakeApi();
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'first try');
    fireEvent.keyDown(el, { key: 'Enter' });
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalled());
    await waitFor(() => expect(el.value).toBe(''));
    fireEvent.keyDown(el, { key: 'ArrowUp' });
    expect(el.value).toBe('first try');
  });
});

describe('sending checks the model first', () => {
  it('a model that does not answer keeps the text, shows the detail, and sends nothing', async () => {
    const api = fakeApi({ checkModel: async () => ({ answers: false, detail: 'Nothing answered at the endpoint.' }) });
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'do it');
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    expect((await screen.findByRole('alert')).textContent).toContain('Nothing answered at the endpoint.');
    expect(api.sendMessage).not.toHaveBeenCalled();
    expect(el.value).toBe('do it');
  });

  it('Retry checks again and then sends the text that was held', async () => {
    let answers = false;
    const api = fakeApi({ checkModel: async () => ({ answers, detail: answers ? 'Answers.' : 'Nothing answered.' }) });
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'do it');
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    await screen.findByRole('alert');
    answers = true;
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await waitFor(() => expect(api.sendMessage).toHaveBeenCalledTimes(1));
    expect(api.sendMessage.mock.calls[0][0]).toMatchObject({ goal: 'do it' });
  });
});

describe('no folder yet', () => {
  it('Send is off and the card offers the folder dialog', async () => {
    const api = fakeApi({ bootstrap: async () => boot({ settings: { config_dir: null, workspace: null, model: null, turn_budget: null, mode: null, theme: 'system' } }) });
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'hello');
    expect((screen.getByRole('button', { name: 'Send' }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Choose a folder to work in' }));
    await waitFor(() => expect(api.chooseFolder).toHaveBeenCalled());
    expect(await screen.findByRole('textbox', { name: 'Message Labmate' })).toBeTruthy();
  });
});

describe('a run in progress', () => {
  function runningApi() {
    return fakeApi({
      bootstrap: async () => boot({ running: ['c1'], conversations: [info()] }),
      openConversation: async () => ({ info: info(), events: [], blocked_reason: null }),
    });
  }

  it('Enter queues the message, the queue shows it, and its remove button takes it out', async () => {
    const api = runningApi();
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'and then test');
    fireEvent.keyDown(el, { key: 'Enter' });
    expect(api.sendMessage).not.toHaveBeenCalled();
    const row = await screen.findByText('and then test');
    expect(row.closest('[data-row="queued"]')).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Remove queued message: and then test' }));
    await waitFor(() => expect(screen.queryByText('and then test')).toBeNull());
  });

  it('the folder cannot change once the chat has a message', async () => {
    const api = runningApi();
    render(<App api={api} />);
    await input();
    fireEvent.click(screen.getByRole('button', { name: 'Add to message' }));
    const choose = await screen.findByRole('menuitem', { name: /Choose workspace/ });
    expect((choose as HTMLButtonElement).disabled).toBe(true);
    expect(choose.textContent).toContain('A chat keeps its folder');
  });

  it('Stop replaces Send when the box is empty, and asks the engine to stop', async () => {
    const api = runningApi();
    render(<App api={api} />);
    await input();
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    await waitFor(() => expect(api.stopRun).toHaveBeenCalledWith('c1'));
  });

  it('two Esc presses within 600 ms stop the run', async () => {
    const api = runningApi();
    render(<App api={api} />);
    const el = await input();
    fireEvent.keyDown(el, { key: 'Escape' });
    fireEvent.keyDown(el, { key: 'Escape' });
    await waitFor(() => expect(api.stopRun).toHaveBeenCalledTimes(1));
  });
});

describe('the input box keeps what was typed', () => {
  it('a draft typed and left is still there when the box is shown again', async () => {
    const api = fakeApi();
    render(<App api={api} />);
    const el = await input();
    typeText(el, 'keep me');
    fireEvent.blur(el);
    await act(async () => {});
    expect((await input()).value).toBe('keep me');
  });
});
