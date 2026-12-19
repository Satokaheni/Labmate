// A turn that throws while it is drawn shows its raw text in its place. The other turns of the
// chat are drawn as they were, so one bad message cannot blank the window.
import { Component, type ReactNode } from 'react';
import styles from './TurnBoundary.module.css';

interface Props {
  /** The turn as plain text: what the reader sees when it cannot be drawn. */
  raw: string;
  children: ReactNode;
}

interface State {
  failed: boolean;
}

export class TurnBoundary extends Component<Props, State> {
  state: State = { failed: false };

  static getDerivedStateFromError(): State {
    return { failed: true };
  }

  // A turn that failed while its text was still arriving is drawn again when the text changes.
  componentDidUpdate(prev: Props) {
    if (this.state.failed && prev.raw !== this.props.raw) this.setState({ failed: false });
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <div data-row="unreadable" className={styles.unreadable}>
        <p className={styles.note}>This message couldn't be drawn.</p>
        <pre className={styles.raw}>{this.props.raw}</pre>
      </div>
    );
  }
}
