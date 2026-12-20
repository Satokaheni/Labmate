// The chat column: every turn of a chat in order. The view follows new content while the reader is at
// the bottom, and stops when they scroll up or unfold a row. A text that cannot be drawn shows its raw
// words (TextBoundary); a turn that cannot be drawn at all says so, and the other turns stay.
import { memo, useLayoutEffect, useRef, type MouseEvent } from 'react';
import type { Chat } from '../state/types';
import { ErrorBoundary } from '../shell/ErrorBoundary';
import { UserBubble } from './UserBubble';
import { TurnView } from './TurnView';
import { isUpKey, needsPin, onScrolled, pinnedAt, readerUp, shouldStick, startFollow, stopFollow, type Follow } from './scroll';
import styles from './ChatView.module.css';

/** Whether something inside the chat scrolls up on its own, so a wheel over it is not the chat's. */
function innerScrollerTakes(target: EventTarget | null, root: HTMLElement): boolean {
  for (let n = target instanceof HTMLElement ? target : null; n && n !== root; n = n.parentElement) {
    if (n.scrollTop > 0 && n.scrollHeight > n.clientHeight) return true;
  }
  return false;
}

function ChatViewImpl({ chat }: { chat: Chat }) {
  const ref = useRef<HTMLDivElement>(null);
  const follow = useRef<Follow>(startFollow);
  const touchY = useRef(0);
  /** A row was just unfolded or folded: once it is laid out, the view follows again if it is at the bottom. */
  const reflow = useRef(false);
  const columnRef = useRef<HTMLDivElement>(null);

  const up = () => {
    follow.current = readerUp(follow.current);
  };
  // Nothing above to scroll to: a key or a touch changes nothing, so it does not stop following either.
  const canScrollUp = () => (ref.current?.scrollTop ?? 0) > 0;
  const onScroll = () => {
    const el = ref.current;
    if (el) follow.current = onScrolled(follow.current, el.scrollTop, el.clientHeight, el.scrollHeight);
  };

  // Pin to the bottom only while following, and only when a height changed.
  const pin = () => {
    const el = ref.current;
    if (!el) return;
    if (reflow.current) {
      reflow.current = false;
      if (shouldStick(el.scrollTop, el.clientHeight, el.scrollHeight)) follow.current = { ...follow.current, stuck: true };
    }
    if (!needsPin(follow.current, el.scrollHeight, el.clientHeight)) return;
    el.scrollTop = el.scrollHeight;
    follow.current = pinnedAt(follow.current, el.scrollTop, el.scrollHeight, el.clientHeight);
  };
  useLayoutEffect(pin);

  // The browser lays out a finished turn, or the window changes size, with no render to pin the view.
  useLayoutEffect(() => {
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(pin);
    if (columnRef.current) observer.observe(columnRef.current);
    if (ref.current) observer.observe(ref.current);
    return () => observer.disconnect();
    // `pin` only reads refs, so one observer is enough for the view's life.
  }, []);

  // A row unfolded or folded is the reader's choice: the view stays where it is, to read the row.
  const onClick = (e: MouseEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    if (target.closest?.('[aria-expanded]')) {
      follow.current = stopFollow(follow.current);
      reflow.current = true;
    }
  };

  const last = chat.turns.length - 1;
  return (
    <div
      className={styles.chat}
      role="log"
      aria-label="Chat"
      aria-live="off"
      ref={ref}
      onScroll={onScroll}
      onClickCapture={onClick}
      onWheel={(e) => {
        const el = ref.current;
        if (e.deltaY < 0 && el && el.scrollTop > 0 && !innerScrollerTakes(e.target, el)) up();
      }}
      onKeyDown={(e) => isUpKey(e.key, e.shiftKey) && canScrollUp() && up()}
      onTouchStart={(e) => (touchY.current = e.touches[0]?.clientY ?? 0)}
      onTouchMove={(e) => {
        const y = e.touches[0]?.clientY ?? 0;
        if (y > touchY.current && canScrollUp()) up(); // finger down: the content scrolls up
        touchY.current = y;
      }}
    >
      <div className={styles.column} ref={columnRef}>
        {chat.turns.map((turn, i) => {
          // A send sets `running` before its turn exists: the old turn with no end is not running.
          const running = chat.running && chat.pending === null && i === last && turn.end === undefined;
          return (
            <ErrorBoundary
              key={`${turn.session}:${turn.turn}`}
              resetKey={`${turn.steps?.length}:${turn.answer?.length}:${turn.end ? 'end' : ''}`}
              fallback={() => <p data-row="unreadable" role="alert">This turn couldn't be drawn</p>}
            >
              <TurnView turn={turn} running={running} approval={running ? chat.approval : undefined} />
            </ErrorBoundary>
          );
        })}
        {chat.pending !== null && (
          <div className={chat.turns.length > 0 ? styles.pendingAfter : undefined}>
            <UserBubble text={chat.pending} />
          </div>
        )}
      </div>
    </div>
  );
}

export const ChatView = memo(ChatViewImpl);
