// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { Markdown } from './Markdown';
import { withApi } from './testing';

afterEach(cleanup);

describe('untrusted content in an answer', () => {
  it('raw_html_is_shown_as_text', () => {
    const { container } = withApi(<Markdown text={'<b>bold</b> and <img src="x" onerror="alert(1)">'} />);
    expect(screen.getByText(/<b>bold<\/b>/)).toBeTruthy();
    expect(container.querySelector('b')).toBeNull();
    expect(container.querySelector('img')).toBeNull();
  });

  it('images_are_never_loaded', () => {
    const { container } = withApi(<Markdown text={'![a cat](https://example.com/cat.png)'} />);
    expect(container.querySelector('img')).toBeNull();
    expect(screen.getByRole('button', { name: 'a cat' })).toBeTruthy();
  });

  it('an_image_without_alt_text_shows_its_address', () => {
    withApi(<Markdown text={'![](https://example.com/cat.png)'} />);
    expect(screen.getByRole('button', { name: 'https://example.com/cat.png' })).toBeTruthy();
  });

  it('a_link_calls_open_link_on_click_only', () => {
    const { container, openLink } = withApi(<Markdown text={'[the paper](https://arxiv.org/abs/1)'} />);
    expect(container.querySelector('a')).toBeNull();
    expect(openLink).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'the paper' }));
    expect(openLink).toHaveBeenCalledTimes(1);
    expect(openLink).toHaveBeenCalledWith('https://arxiv.org/abs/1');
  });

  it('a_javascript_link_is_plain_text', () => {
    const { container, openLink } = withApi(<Markdown text={'[click](javascript:alert(1))'} />);
    expect(screen.getByText('click')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'click' })).toBeNull();
    expect(container.querySelector('a')).toBeNull();
    expect(openLink).not.toHaveBeenCalled();
  });

  it('each_link_title_shows_its_real_address', () => {
    withApi(<Markdown text={'[the paper](https://arxiv.org/abs/1)'} />);
    expect(screen.getByRole('button', { name: 'the paper' }).getAttribute('title')).toBe('https://arxiv.org/abs/1');
  });

  it('a_link_whose_text_is_its_address_has_no_extra_title', () => {
    withApi(<Markdown text={'https://arxiv.org/abs/1'} />);
    const button = screen.getByRole('button', { name: 'https://arxiv.org/abs/1' });
    expect(button.getAttribute('title')).toBeNull();
  });

  it('maths_renders_and_cannot_make_a_link', () => {
    const { container } = withApi(<Markdown text={'$x^2$ and \\href{javascript:alert(1)}{x}'} />);
    expect(container.querySelector('.katex')).not.toBeNull();
    expect(container.querySelector('a')).toBeNull();
  });
});

describe('maths and links in an answer', () => {
  it('dollars inside inline code are code, and open no maths', () => {
    const { container } = withApi(<Markdown text={'In bash `$$` is the PID.'} />);
    expect(screen.getByText('$$').tagName).toBe('CODE');
    expect(container.querySelector('.katex')).toBeNull();
    // No dollars are added after the sentence.
    expect(container.textContent).toBe('In bash $$ is the PID.');
  });

  it('a formula alone on its line is drawn as a display formula', () => {
    const { container } = withApi(<Markdown text={'Before.\n\n$$x^2$$\n\nAfter.'} />);
    expect(container.querySelector('.katex-display')).not.toBeNull();
  });

  it('a formula between the bracket pair \\[ and \\] is drawn as a display formula', () => {
    const { container } = withApi(<Markdown text={'Before.\n\n\\[x^2\\]\n\nAfter.'} />);
    expect(container.querySelector('.katex-display')).not.toBeNull();
  });

  it('the layout classes a formula is drawn with are the ones the stylesheet styles', () => {
    const { container } = withApi(<Markdown text={'$x^{2} + \\frac{1}{2}$'} />);
    // Vitest runs from the app's folder, so the installed stylesheet is one path away.
    const css = readFileSync(resolve(process.cwd(), 'node_modules/katex/dist/katex.min.css'), 'utf8');
    const used = new Set<string>();
    container.querySelectorAll('.katex [class]').forEach((el) => el.classList.forEach((c) => used.add(c)));
    // The stylesheet sizes these by their katex- names. A render that used the bare names draws with no sizes.
    for (const c of ['katex-base', 'katex-strut', 'katex-sizing']) {
      expect(used.has(c), c).toBe(true);
      expect(css, c).toContain(`.${c}`);
    }
  });

  it('an image inside a link is the link alone: one address opens, with the image text', () => {
    const { openLink } = withApi(<Markdown text={'[![build](https://img.example/b.svg)](https://ci.example/run)'} />);
    const buttons = screen.getAllByRole('button');
    expect(buttons).toHaveLength(1);
    expect(buttons[0].textContent).toBe('build');
    fireEvent.click(buttons[0]);
    expect(openLink).toHaveBeenCalledTimes(1);
    expect(openLink).toHaveBeenCalledWith('https://ci.example/run');
  });

  it('a link that will not open says so, rather than failing silently', async () => {
    const { openLink } = withApi(<Markdown text={'[docs](https://example.com/docs)'} />);
    openLink.mockRejectedValueOnce(new Error('refused'));
    fireEvent.click(screen.getByRole('button', { name: 'docs' }));
    await waitFor(() => expect(screen.getByText("Couldn't open the link")).toBeTruthy());
  });
});
