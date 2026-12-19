import type { Api } from './api/types';
import { ApiProvider } from './api/context';
import { StoreProvider } from './state/context';
import { Frame } from './shell/Frame';
import { Mark } from './shell/Mark';

export function App({ api }: { api: Api }) {
  return (
    <ApiProvider api={api}>
      <StoreProvider>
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
