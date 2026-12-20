import { describe, expect, it } from 'vitest';
import { CANNOT_DRAW, UNSAVED_TURN, deleteQuestion, missingFolder } from './notices';

describe('the window\'s sentences', () => {
  it('an unsaved turn says what may have happened', () => {
    expect(UNSAVED_TURN).toBe("This turn wasn't saved to the conversation. It may have been continued somewhere else, or the store couldn't be written.");
  });

  it('a missing folder names the folder and says the chat can only be read', () => {
    expect(missingFolder('/work/api')).toBe('The folder /work/api no longer exists, so this chat can be read but not continued.');
  });

  it('the delete question quotes the title and says it is final', () => {
    expect(deleteQuestion('Fix average()')).toBe('Delete "Fix average()"? Its messages and trace are removed for good.');
  });

  it('a chat that cannot be drawn says so in those words', () => {
    expect(CANNOT_DRAW).toBe("This chat couldn't be drawn");
  });
});
