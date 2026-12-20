// @vitest-environment jsdom
import { afterEach, describe, expect, it } from 'vitest';
import { guardContextMenu } from './contextMenu';

let off = () => {};
afterEach(() => {
  off();
  document.body.innerHTML = '';
});

const menuOn = (el: Element) => el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));

describe('the right-click menu in a release build', () => {
  it('is shut over plain page text and buttons', () => {
    document.body.innerHTML = '<p id="t">text</p><button id="b">b</button>';
    off = guardContextMenu(document, false);
    expect(menuOn(document.getElementById('t')!)).toBe(false);
    expect(menuOn(document.getElementById('b')!)).toBe(false);
  });

  it('opens over a text field and a text area', () => {
    document.body.innerHTML = '<input id="i"><textarea id="a"></textarea>';
    off = guardContextMenu(document, false);
    expect(menuOn(document.getElementById('i')!)).toBe(true);
    expect(menuOn(document.getElementById('a')!)).toBe(true);
  });

  it('opens over selected text', () => {
    document.body.innerHTML = '<p id="t">some text</p>';
    off = guardContextMenu(document, false);
    const range = document.createRange();
    range.selectNodeContents(document.getElementById('t')!);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(range);
    expect(menuOn(document.getElementById('t')!)).toBe(true);
  });

  it('a development build keeps it everywhere', () => {
    document.body.innerHTML = '<p id="t">text</p>';
    off = guardContextMenu(document, true);
    expect(menuOn(document.getElementById('t')!)).toBe(true);
  });
});
