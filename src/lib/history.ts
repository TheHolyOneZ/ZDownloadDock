import { create } from 'zustand';
import { ask, commands } from './backend';
import type { Finished } from './bindings';
import type { Period } from './statistics';

interface HistoryState {
  files: readonly Finished[];
  problem: string | null;
  period: Period;
  setPeriod: (period: Period) => void;
}

export const useHistory = create<HistoryState>((set) => ({
  files: [],
  problem: null,
  period: 'week',
  setPeriod: (period) => set({ period }),
}));

export async function loadHistory(): Promise<void> {
  const now = new Date();
  const since = new Date(now.getFullYear() - 1, 0, 1).getTime();
  try {
    useHistory.setState({ files: await ask(commands.history(since)), problem: null });
  } catch (error) {
    useHistory.setState({ problem: error instanceof Error ? error.message : String(error) });
  }
}

export async function clearHistory(): Promise<void> {
  await ask(commands.clearHistory());
  await loadHistory();
}
