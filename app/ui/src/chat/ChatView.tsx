// The chat column: every turn of a chat in order, with the follow rule of the spike. The view
// follows new content while the reader is at the bottom, and stops when they scroll up.
import { memo, useLayoutEffect, useRef } from 'react';
import type { Chat } from '../state/types';
import { UserBubble } from './UserBubble';
import { TurnView } from './TurnView';
import { isUpKey, needsPin, onScrolled, pinnedAt, readerUp, startFollow, type Follow } from './scroll';
import styles from './ChatView.module.css';

function ChatViewImpl({ chat }: { chat: Chat }) {
  const ref = useRef<HTMLDivElement>(null);
  const follow = useRef<Follow>(startFollow);
  const touchY = useRef(0);
  const columnRef = useRef<HTMLDivElement>(null);

  const up = () => {
    follow.current = readerUp(follow.current);
  };
  const onScroll = () => {
    const el = ref.current;
    if (el) follow.current = onScrolled(follow.current, el.scrollTop, el.clientHeight, el.scrollHeight);
  };

  // Pin to the bottom only while following, and only when the height changed.
  const pin = () => {
    const el = ref.current;
    if (!el || !needsPin(follow.current, el.scrollHeight)) return;
    el.scrollTop = el.scrollHeight;
    follow.current = pinnedAt(follow.current, el.scrollTop, el.scrollHeight);
  };
  useLayoutEffect(pin);

  // The browser lays out a finished turn lazily, so the column can grow or shrink with no render
  // to pin it. Follow those changes too.
  useLayoutEffect(() => {
    const column = columnRef.current;
    if (!column || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(pin);
    observer.observe(column);
    return () => observer.disconnect();
    // `pin` only reads refs, so one observer is enough for the view's life.
  }, []);

  const last = chat.turns.length - 1;
  return (
    <div
      className={styles.chat}
      role="log"
      aria-label="Chat"
      aria-live="off"
      ref={ref}
      onScroll={onScroll}
      onWheel={(e) => e.deltaY < 0 && up()}
      onKeyDown={(e) => isUpKey(e.key, e.shiftKey) && up()}
      onTouchStart={(e) => (touchY.current = e.touches[0]?.clientY ?? 0)}
      onTouchMove={(e) => {
        const y = e.touches[0]?.clientY ?? 0;
        if (y > touchY.current) up(); // finger down: the content scrolls up
        touchY.current = y;
      }}
    >
      <div className={styles.column} ref={columnRef}>
        {chat.turns.map((turn, i) => {
          const running = chat.running && i === last && turn.end === undefined;
          return (
            <TurnView
              key={`${turn.session}:${turn.turn}`}
              turn={turn}
              running={running}
              approval={running ? chat.approval : undefined}
            />
          );
        })}
        {chat.pending !== null && <UserBubble text={chat.pending} />}
      </div>
    </div>
  );
}

export const ChatView = memo(ChatViewImpl);
