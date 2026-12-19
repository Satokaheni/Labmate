// The line under the box: how fast the last model call ran, and how full the context is. Shown
// only when there is a last call; the context only when the model's window is known.
import { contextMeter, tokensPerSecond } from './labels';
import styles from './composer.module.css';

interface MetersProps {
  lastCall: { tokensPerSecond: number; promptTokens: number } | undefined;
  contextWindow: number;
}

export function Meters({ lastCall, contextWindow }: MetersProps) {
  if (!lastCall) return null;
  const ctx = contextMeter(lastCall.promptTokens, contextWindow);
  return (
    <div className={styles.meters}>
      <span>{tokensPerSecond(lastCall.tokensPerSecond)}</span>
      {ctx && <span data-warn={ctx.percent >= 70 ? 'true' : 'false'}>{ctx.text}</span>}
    </div>
  );
}
