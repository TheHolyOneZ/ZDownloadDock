import { useEffect, useRef, useState } from 'react';
import type { Download } from '@/lib/bindings';

const LEAVES_IN = 200;
const MOST = 12;

export interface Leaving {
  download: Download;
  index: number;
}

export function useLeaving(visible: readonly Download[], scope: string): readonly Leaving[] {
  const before = useRef({ visible, scope });
  const [leaving, setLeaving] = useState<readonly Leaving[]>([]);

  useEffect(() => {
    const last = before.current;
    before.current = { visible, scope };
    if (last.visible === visible || last.scope !== scope) return;
    const now = new Set(visible.map((download) => download.id));
    const gone: Leaving[] = [];
    last.visible.forEach((download, index) => {
      if (gone.length < MOST && !now.has(download.id)) gone.push({ download, index });
    });
    if (gone.length === 0) return;
    setLeaving((current) => [...current, ...gone]);
    const timer = setTimeout(
      () => setLeaving((current) => current.filter((item) => !gone.includes(item))),
      LEAVES_IN,
    );
    return () => {
      if (document.hidden) clearTimeout(timer);
    };
  }, [visible, scope]);

  return leaving;
}
