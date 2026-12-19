import type { Api } from './api/types';
import { ApiProvider } from './api/context';
import { StoreProvider } from './state/context';
import { useStore } from './state/context';
import { useStartError } from './state/hooks';
import { Frame } from './shell/Frame';
import { Mark } from './shell/Mark';

/** Says why the store could not start, with a way to try again. The window is up either way. */
export function StartNotice() {
  const store = useStore();
  const error = useStartError();
  if (error === null) return null;
  return (
    <div role="alert" className="start-notice">
      <p>Labmate could not start: {error}</p>
      <button type="button" onClick={() => void store.start()}>
        Try again
      </button>
    </div>
  );
}

export function App({ api }: { api: Api }) {
  return (
    <ApiProvider api={api}>
      <StoreProvider>
        <StartNotice />
        <Frame
          sidebar={
            <div className="brand">
              <Mark size={20} />
              <span>Labmate</span>
            </div>
          }
        />
      </StoreProvider>
    </ApiProvider>
  );
}
