// @vitest-environment jsdom
import { cleanup, fireEvent, screen } from '@testing-library/react';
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
