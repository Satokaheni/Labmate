// A text that throws while it is drawn shows its raw words in its place. The rest of the turn (tool
// rows, other texts) and the other turns are drawn as they were, so one bad text cannot blank them.
import { Component, type ReactNode } from 'react';
import styles from './TextBoundary.module.css';

interface Props {
  /** The text as written: what the reader sees when it cannot be drawn. */
  raw: string;
  /** The text is final: its turn or step is over. A failed text is drawn once more then. */
  ended: boolean;
  children: ReactNode;
}

interface State {
  failed: boolean;
}

export class TextBoundary extends Component<Props, State> {
  state: State = { failed: false };

  static getDerivedStateFromError(): State {
    return { failed: true };
  }

  // A text that failed while it was still arriving is drawn again when it changes, and once it is final.
  componentDidUpdate(prev: Props) {
    if (this.state.failed && (prev.raw !== this.props.raw || prev.ended !== this.props.ended)) this.setState({ failed: false });
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <div data-row="unreadable" className={styles.unreadable}>
        <p className={styles.note}>This text couldn't be drawn.</p>
        <pre className={styles.raw}>{this.props.raw}</pre>
      </div>
    );
  }
}
