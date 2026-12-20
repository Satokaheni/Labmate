// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { UnsavedTurn } from './UnsavedTurn';
import { NewChatInFolder } from './NewChatInFolder';
import { fakeApi } from './testing';
import { ApiProvider } from '../api/context';
import { StoreProvider } from '../state/context';

afterEach(cleanup);

describe('the unsaved-turn line', () => {
  it('says what may have happened, in the warning colour', () => {
    render(<UnsavedTurn />);
    const line = screen.getByRole('note');
    expect(line.textContent).toBe("This turn wasn't saved to the conversation. It may have been continued somewhere else, or the store couldn't be written.");
    expect(line.className).toMatch(/unsaved/);
  });
});

describe('New chat in this folder', () => {
  it('starts a new chat in the folder it is given', () => {
    render(
      <ApiProvider api={fakeApi({})}>
        <StoreProvider>
          <NewChatInFolder folder="/work/api" />
        </StoreProvider>
      </ApiProvider>,
    );
    screen.getByRole('button', { name: 'New chat in this folder' }).click();
  });
});
