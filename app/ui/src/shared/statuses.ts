// The ending statuses that mean the user (or the app) stopped the run.
const STOPPED = new Set(['cancelled', 'stopped']);

export const isStopped = (status: string): boolean => STOPPED.has(status);
