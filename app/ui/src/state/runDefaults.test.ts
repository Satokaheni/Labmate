import { describe, expect, it } from 'vitest';
import type { Bootstrap } from '../bindings/Bootstrap';
import type { Settings } from '../bindings/Settings';
import { runDefaults } from './helpers';
import { bootstrapWith } from './storeHarness';

const MODELS = [
  { name: 'thinker', provider: 'openai', context_window: 1000, turn_budget: 10, can_set_budget: true },
  { name: 'plain', provider: 'claude_cli', context_window: 1000, turn_budget: 10, can_set_budget: false },
];

function boot(settings: Partial<Settings>): Bootstrap {
  const b = bootstrapWith([], settings);
  return { ...b, config: { state: 'ready', dir: '/cfg', models: MODELS, default_model: 'thinker', default_mode: 'workspace-write' } };
}

describe('what a message runs with', () => {
  it('is the saved model, budget and mode', () => {
    expect(runDefaults(boot({ model: 'thinker', turn_budget: 40, mode: 'read-only' }))).toEqual({ model: 'thinker', turn_budget: 40, mode: 'read-only' });
  });

  it('keeps the saved budget out of a request for a model that cannot take one', () => {
    expect(runDefaults(boot({ model: 'plain', turn_budget: 40 })).turn_budget).toBeNull();
  });

  it('a saved model that models.toml no longer defines becomes the config default, and its budget rule applies', () => {
    const run = runDefaults(boot({ model: 'retired', turn_budget: 40 }));
    expect(run.model).toBe('thinker');
    expect(run.turn_budget).toBe(40);
  });

  it('no saved model is the config default', () => {
    expect(runDefaults(boot({ model: null })).model).toBe('thinker');
  });

  it('a mode it does not know is workspace write', () => {
    expect(runDefaults(boot({ mode: 'root' })).mode).toBe('workspace-write');
  });
});
