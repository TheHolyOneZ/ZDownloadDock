import { create } from 'zustand';

const LASTS = 1400;

type Moment = 'finished' | 'unpacked';

export const useMoments = create<Record<Moment, ReadonlySet<number>>>(() => ({
  finished: new Set(),
  unpacked: new Set(),
}));

export function celebrate(moment: Moment, ids: readonly number[]): void {
  if (ids.length === 0) return;
  useMoments.setState((state) => ({ [moment]: new Set([...state[moment], ...ids]) }));
  setTimeout(() => {
    useMoments.setState((state) => {
      const rest = new Set(state[moment]);
      for (const id of ids) rest.delete(id);
      return { [moment]: rest };
    });
  }, LASTS);
}
