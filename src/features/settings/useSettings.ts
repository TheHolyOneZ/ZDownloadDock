import { useState } from 'react';
import type { Settings } from '@/lib/bindings';
import { useDock } from '@/lib/store';

export interface SettingsPageProps {
  settings: Settings;
  change: (part: Partial<Settings>) => void;
}

export function useSettings() {
  const settings = useDock((state) => state.settings);
  const changeSettings = useDock((state) => state.changeSettings);
  const [problem, setProblem] = useState<string | null>(null);
  const change = (part: Partial<Settings>) => {
    setProblem(null);
    changeSettings(part).catch((error: unknown) =>
      setProblem(error instanceof Error ? error.message : String(error)),
    );
  };
  return { settings, change, problem };
}
