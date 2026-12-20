// A notice above the box: what failed, in the engine's own words, with Retry where a retry can
// help and a close button where the notice can be dismissed.
import styles from './notices.module.css';

interface BannerProps {
  message: string;
  onRetry?: () => void;
  /** The retry's words, when "Retry" is not the right ones. */
  retryLabel?: string;
  action?: { label: string; onClick: () => void };
  onClose?: () => void;
}

export function Banner({ message, onRetry, retryLabel = 'Retry', action, onClose }: BannerProps) {
  return (
    <div role="alert" className={styles.banner}>
      <span className={styles.bannerText}>{message}</span>
      {onRetry && (
        <button type="button" className={styles.bannerButton} onClick={onRetry}>
          {retryLabel}
        </button>
      )}
      {action && (
        <button type="button" className={styles.bannerButton} onClick={action.onClick}>
          {action.label}
        </button>
      )}
      {onClose && (
        <button type="button" className={styles.close} aria-label="Close" onClick={onClose}>
          ×
        </button>
      )}
    </div>
  );
}
