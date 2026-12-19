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
  }, [store]);
  return <StoreContext.Provider value={store}>{children}</StoreContext.Provider>;
}

export function useStore(): Store {
  const store = useContext(StoreContext);
  if (!store) throw new Error('useStore needs a StoreProvider above it');
  return store;
}
