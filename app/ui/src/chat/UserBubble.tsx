// The user's message: a bubble on the right, in the soft accent colour.
import styles from './UserBubble.module.css';

export function UserBubble({ text }: { text: string }) {
  return (
    <div data-row="user" className={styles.bubble}>
      {text}
    </div>
  );
}
