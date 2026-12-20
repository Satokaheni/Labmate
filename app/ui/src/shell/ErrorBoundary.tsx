// Catches a draw error in its part of the window and shows the error's text in its place. A new key
// (another chat) clears it, so a broken chat does not stop the rest of the app.
import { Component, type ErrorInfo, type ReactNode } from 'react';
import { CANNOT_DRAW } from './notices';

interface Props {
  resetKey: string;
  /** What shows in its place; the default is the chat column's full-frame sentence. */
  fallback?: (error: Error) => ReactNode;
  children: ReactNode;
}

interface State {
  error: Error | null;
  key: string;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null, key: this.props.resetKey };

  static getDerivedStateFromError(error: Error): Partial<State> {
    return { error };
  }

  static getDerivedStateFromProps(props: Props, state: State): Partial<State> | null {
    return props.resetKey !== state.key ? { error: null, key: props.resetKey } : null;
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error(error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (error && this.props.fallback) return this.props.fallback(error);
    if (error) {
      return (
        <div className="frame-body boundary" role="alert">
          <p className="boundary-title">{CANNOT_DRAW}</p>
          <p className="boundary-detail">{error.message}</p>
        </div>
      );
    }
    return this.props.children;
  }
}
