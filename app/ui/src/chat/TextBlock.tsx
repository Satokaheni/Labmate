// Text between two tool calls: markdown in the secondary colour, streamed like the answer.
import { memo } from 'react';
import { Answer } from './Answer';
import styles from './TextBlock.module.css';

function TextBlockImpl({ text, live }: { text: string; live: boolean }) {
  return (
    <div data-row="text" className={styles.text}>
      <Answer text={text} streaming={live} />
    </div>
  );
}

export const TextBlock = memo(TextBlockImpl);
