import { useEffect, useSyncExternalStore } from 'react';
import type { Settings } from './bindings';

export function useMedia(query: string): boolean {
  return useSyncExternalStore(
    (notify) => {
      const list = window.matchMedia(query);
      list.addEventListener('change', notify);
      return () => list.removeEventListener('change', notify);
    },
    () => window.matchMedia(query).matches,
  );
}

export function useAppearance(settings: Settings | null): { light: boolean; still: boolean } {
  const systemLight = useMedia('(prefers-color-scheme: light)');
  const systemStill = useMedia('(prefers-reduced-motion: reduce)');
  const choice = settings?.appearance ?? 'dark';
  const light = choice === 'light' || (choice === 'system' && systemLight);
  const still = systemStill || (settings?.reduceMotion ?? false);

  useEffect(() => {
    document.documentElement.dataset.theme = light ? 'light' : 'dark';
    document.documentElement.dataset.motion = still ? 'still' : 'free';
  }, [light, still]);

  return { light, still };
}

const REST_AFTER = 30_000;
const STIRRING = ['pointermove', 'pointerdown', 'wheel', 'keydown', 'focus'] as const;

export function useAwake(): void {
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const set = (awake: boolean) => {
      document.documentElement.dataset.awake = awake ? 'yes' : 'no';
    };
    const rest = () => {
      clearTimeout(timer);
      set(false);
    };
    const stir = () => {
      clearTimeout(timer);
      set(document.hasFocus());
      timer = setTimeout(rest, REST_AFTER);
    };
    stir();
    for (const name of STIRRING) window.addEventListener(name, stir, { passive: true });
    window.addEventListener('blur', rest);
    return () => {
      clearTimeout(timer);
      for (const name of STIRRING) window.removeEventListener(name, stir);
      window.removeEventListener('blur', rest);
    };
  }, []);
}
