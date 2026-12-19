// Asks the engine whether a model answers. A check that fails to run is reported as not answering,
// with the reason, so the view never shows a model as working when nothing was asked.
import { useCallback, useEffect, useRef, useState } from 'react';
import type { Api } from '../api/types';
import { useApi } from '../api/context';
import { errorText } from '../state/helpers';

export type Check = { status: 'checking' } | { status: 'done'; answers: boolean; detail: string };

export async function checkNow(api: Api, name: string): Promise<{ answers: boolean; detail: string }> {
  try {
    const r = await api.checkModel(name);
    return { answers: r.answers, detail: r.detail };
  } catch (e) {
    return { answers: false, detail: errorText(e) };
  }
}

/** The checks shown in the model menu. Each model's result lands when its check does. */
export function useModelChecks() {
  const api = useApi();
  const [checks, setChecks] = useState<Record<string, Check>>({});
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const checkOne = useCallback(
    (name: string) => {
      setChecks((c) => ({ ...c, [name]: { status: 'checking' } }));
      void checkNow(api, name).then((result) => {
        if (alive.current) setChecks((c) => ({ ...c, [name]: { status: 'done', ...result } }));
      });
    },
    [api],
  );

  const checkAll = useCallback((names: string[]) => names.forEach(checkOne), [checkOne]);
  return { checks, checkOne, checkAll };
}
