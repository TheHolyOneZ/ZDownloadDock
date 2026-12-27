import { type PointerEvent, type ReactNode, useCallback, useState } from 'react';

const HALF_WIDTH = 84;

interface Place {
  mark: string;
  x: number;
  y: number;
}

export function useTip() {
  const [tip, setTip] = useState<Place | null>(null);
  const onPointerMove = useCallback((event: PointerEvent<HTMLElement>) => {
    const found = (event.target as Element).closest<HTMLElement>('[data-mark]');
    const mark = found?.dataset.mark;
    if (!found || mark === undefined) {
      setTip(null);
      return;
    }
    const area = event.currentTarget.getBoundingClientRect();
    const top = (found.querySelector('[data-top]') ?? found).getBoundingClientRect().top;
    const box = found.getBoundingClientRect();
    const middle = box.left + box.width / 2 - area.left;
    const x = Math.max(HALF_WIDTH, Math.min(area.width - HALF_WIDTH, middle));
    const y = top - area.top - 8;
    setTip((current) =>
      current?.mark === mark && current.x === x && current.y === y ? current : { mark, x, y },
    );
  }, []);
  const onPointerLeave = useCallback(() => setTip(null), []);
  return { tip, area: { onPointerMove, onPointerLeave } };
}

export function Tip({ place, children }: { place: Place; children: ReactNode }) {
  return (
    <div
      aria-hidden="true"
      className="tip pointer-events-none absolute top-0 left-0 z-10 w-max rounded-inner px-3 py-2 text-left"
      style={{ transform: `translate(${place.x}px, ${place.y}px) translate(-50%, -100%)` }}
    >
      {children}
    </div>
  );
}
