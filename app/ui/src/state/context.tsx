import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';
import { useApi } from '../api/context';
import { createStore, type Store } from './store';

const StoreContext = createContext<Store | null>(null);

/** Makes the one store for the app, and starts it once the view is mounted. */
export function StoreProvider({ children }: { children: ReactNode }) {
  const api = useApi();
  const [store] = useState(() => createStore(api));
  useEffect(() => {
    void store.start();
    // Development only: `?dump=1` lets a check read the whole store from the page.
    if (import.meta.env.DEV && new URLSearchParams(window.location.search).get('dump') === '1') {
      const debug = window as unknown as { labmateDump: () => string; labmateStore: Store };
      debug.labmateDump = () => JSON.stringify(store.getState());
      debug.labmateStore = store;
    }
  }, [store]);
  return <StoreContext.Provider value={store}>{children}</StoreContext.Provider>;
}

export function useStore(): Store {
  const store = useContext(StoreContext);
  if (!store) throw new Error('useStore needs a StoreProvider above it');
  return store;
}
