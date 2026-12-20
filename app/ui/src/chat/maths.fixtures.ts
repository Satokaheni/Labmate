// Texts for the maths tests, shared by the one-shot rows and the one-character-at-a-time stream.

/** Every row of the review's tables: its name, the text the model writes, and the HTML it must come out as. */
export const ROWS: [string, string, string][] = [
  // P3: prices around other Markdown
  ['bold prices', '**$1.63** on the small pod and **$2.63** on the large one', '<p><strong>$1.63</strong> on the small pod and <strong>$2.63</strong> on the large one</p>'],
  ['code between prices', '$5 with `small` and $10 with `large`', '<p>$5 with <code>small</code> and $10 with <code>large</code></p>'],
  ['a link between prices', '$5 ([details](https://x.example/a)) or $10', '<p>$5 (<a>details</a>) or $10</p>'],
  ['a price, then two formulas', 'At $2 a run, where $n$ is the count and $m$ the size', '<p>At $2 a run, where ⟦n⟧ is the count and ⟦m⟧ the size</p>'],
  ['a range and escaped dollars', '$5-$10 and \\$5 and \\$10', '<p>$5-$10 and $5 and $10</p>'],
  ['a price in a table cell', '| plan | cost |\n|---|---|\n| $x$ | $5 |', '<table><thead><tr><th>plan</th><th>cost</th></tr></thead><tbody><tr><td>⟦x⟧</td><td>$5</td></tr></tbody></table>'],
  ['one price per item', '- small: **$1.63**\n- large: **$2.63**', '<ul><li>small: <strong>$1.63</strong></li><li>large: <strong>$2.63</strong></li></ul>'],
  ['formulas and prices in one sentence', 'With $n = 100$ samples at $2 each, the cost $C = 2n$ is $200.', '<p>With ⟦n = 100⟧ samples at $2 each, the cost ⟦C = 2n⟧ is $200.</p>'],
  ['emphasis, a price and a formula', '*a* costs $5 and **b** and $x$', '<p><em>a</em> costs $5 and <strong>b</strong> and ⟦x⟧</p>'],
  // R55: the five dollar texts
  ['two prices', 'It costs $5 for one and $10 for two.', '<p>It costs $5 for one and $10 for two.</p>'],
  ['two variables', 'Set $HOME and $PATH first.', '<p>Set $HOME and $PATH first.</p>'],
  ['$x$', '$x$', '<p>⟦x⟧</p>'],
  ['$n = 0$.', '$n = 0$.', '<p>⟦n = 0⟧.</p>'],
  ['between $a$ and $b$', 'between $a$ and $b$', '<p>between ⟦a⟧ and ⟦b⟧</p>'],
  // P4: \( \) and \[ \]
  ['single letter', '\\(n\\)', '<p>⟦n⟧</p>'],
  ['two inline formulas', 'where \\(n\\) is the size and \\(x_i\\) a value', '<p>where ⟦n⟧ is the size and ⟦x_i⟧ a value</p>'],
  ['a comparison and a call', 'with \\(p < 0.05\\) in \\(O(n)\\) time', '<p>with ⟦p < 0.05⟧ in ⟦O(n)⟧ time</p>'],
  ['a display sum alone', '\\[ a + b \\]', '⟦D:a + b⟧'],
  ['a display comparison alone', '\\[ y > 0 \\]', '⟦D:y > 0⟧'],
  ['stars in two formulas', 'The policy \\(\\pi^*\\) and the value \\(Q^*\\) differ.', '<p>The policy ⟦\\pi^*⟧ and the value ⟦Q^*⟧ differ.</p>'],
  ['escapes and entities beside a formula', 'See \\[1\\], 5\\% more, and \\(p = 0.05\\).', '<p>See [1], 5% more, and ⟦p = 0.05⟧.</p>'],
  ['an entity beside a formula', 'R&amp;D with \\(x^2\\)', '<p>R&D with ⟦x^2⟧</p>'],
  ['lines that start with + and -', '\\[\nL = a\n  + b\n  - c\n\\]', '⟦D:L = a + b - c⟧'],
  ['a line that is only =', '\\[\nx\n=\ny\n\\]', '⟦D:x = y⟧'],
  ['\\[ in a quote, + line', '> \\[\n> x^2\n> + y\n> \\]', '<blockquote>⟦D:x^2 + y⟧</blockquote>'],
  ['\\[ in a quote, = line', '> \\[\n> x^2\n> = y\n> \\]', '<blockquote>⟦D:x^2 = y⟧</blockquote>'],
  ['\\( over two quoted lines', '> where \\(x^2\n> = y\\) holds', '<blockquote><p>where ⟦x^2 = y⟧ holds</p></blockquote>'],
  ['a note in brackets', '\\[TODO: rename user_id\\]', '<p>[TODO: rename user_id]</p>'],
  ['a file name in brackets', '\\[see file_name.py\\]', '<p>[see file_name.py]</p>'],
  ['a note, as written', '\\[TODO fix this\\]', '<p>[TODO fix this]</p>'],
  ['a number', '\\[1\\]', '<p>[1]</p>'],
  ['a reference line', '\\[1\\] Smith, 2020.', '<p>[1] Smith, 2020.</p>'],
  ['a citation in a sentence', 'This sentence has **bold** words and cites \\[1\\] before it goes on.', '<p>This sentence has <strong>bold</strong> words and cites [1] before it goes on.</p>'],
  ['aligned lines', '\\[\n\\begin{aligned}\na &= b \\\\\nc &= d\n\\end{aligned}\n\\]', '⟦D:\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}⟧'],
  ['\\[ on a line of its own', 'We get\n\\[ a = b \\]\nso done.', '<p>We get</p>⟦D:a = b⟧<p>so done.</p>'],
  ['$$ on a line of its own', 'We get\n$$a=b$$\nso done.', '<p>We get</p>⟦D:a=b⟧<p>so done.</p>'],
  ['a formula in a link', '[\\(x^2\\)](https://x.example)', '<p><a>⟦x^2⟧</a></p>'],
  ['a \\( that never closes in its paragraph', 'a \\(x\n\nb\\)', '<p>a (x</p><p>b)</p>'],
  ['a \\[ with a blank line inside', '\\[ a\n\nb \\]', '<p>[ a</p><p>b ]</p>'],
  // N1
  ['\\[ over three lines, then text', '\\[ a = b +\nc\n\\]\n\nAfter **bold**.', '⟦D:a = b + c⟧<p>After <strong>bold</strong>.</p>'],
  ['\\[ alone, the formula on the next line', 'A\n\n\\[\na = b \\]\n\nAfter **bold**.', '<p>A</p>⟦D:a = b⟧<p>After <strong>bold</strong>.</p>'],
  ['two $$ formulas on one line', '$$a$$ and $$b$$', '<p>⟦a⟧ and ⟦b⟧</p>'],
  ['$$ as before', 'Before.\n\n$$a = b$$\n\nAfter.', '<p>Before.</p>⟦D:a = b⟧<p>After.</p>'],
  ['$$ over lines as before', 'Variance:\n\n$$\n\\sigma^2 = \\frac{1}{n}\n$$', '<p>Variance:</p>⟦D:\\sigma^2 = \\frac{1}{n}⟧'],
  // nothing inside a formula is Markdown
  ['stars in $…$', '$a*b*c$', '<p>⟦a*b*c⟧</p>'],
  ['stars in \\(…\\)', '\\(a *b* c\\)', '<p>⟦a *b* c⟧</p>'],
  ['stars in \\[…\\]', '\\[ a + *b* c \\]', '⟦D:a + *b* c⟧'],
  ['stars in $$…$$', '$$a*b*c$$', '⟦D:a*b*c⟧'],
  // code is never touched
  ['maths marks in inline code', '`\\(x\\)` and `$a$` and `$$b$$`', '<p><code>\\(x\\)</code> and <code>$a$</code> and <code>$$b$$</code></p>'],
];

/** Lists that follow their intro line, or are spread out by blank lines: split and drawn the same as the whole text. */
export const LIST_TEXTS: [string, string][] = [
  ['intro line, then a loose list with a fence', 'Here are the steps:\n1. First:\n\n   ```bash\n   ls -la\n   ```\n\n2. Second one\n\nDone **now**.'],
  ['the same, fence four spaces in', 'Here are the steps:\n1. First:\n\n    ```bash\n    ls -la\n    ```\n\n2. Second one\n\nDone **now**.'],
  ['intro paragraph, list four spaces in', 'Steps:\n\n1. First:\n\n    ```bash\n    ls -la\n    ```\n\n2. Second one\n\nDone **now**.'],
  ['intro line, loose bullets', 'What I found:\n- one thing\n\n- another thing\n\n- a third\n\nThat is **all**.'],
  ['bold headings with lists', '**Setup**\n- one\n- two\n\n**Run**\n- three\n\n- four\n\nEnd.'],
  ['loose list, then text, then bullets', 'Steps:\n\n1. a\n\n2. b\n\nOrdinary text.\n\n- x\n- y\n\nMore.'],
  ['fence on the marker line', '1. ```bash\n   ls\n   ```\n\n2. next\n\nText **bold**.\n\n```py\nx = 1\n```\n\nEnd.'],
  ['nested loose list', '- a\n\n  - b\n\n    more\n\n- c\n\nText.'],
  ['two kinds of list', '1. a\n\n- b\n\n2. c\n\nEnd.'],
  ['list, then code at the margin', '1. Do this:\n\n```bash\nls\n```\n\n2. Then this.\n\nEnd.'],
  ['numbers after a list', '1. a\n\n2020 was good.\n\nEnd.'],
  ['a list that is only a number so far, then more', 'Steps:\n\n1. one\n\n2. two\n\n3. three\n\nDone.'],
];
