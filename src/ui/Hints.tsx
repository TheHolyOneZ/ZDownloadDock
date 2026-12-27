import { useEffect, useState } from 'react';

const WAIT = 500;
const STILL_WARM = 300;
const EDGE = 70;
const ROOM_ABOVE = 44;
const GAP = 8;

interface Hint {
  text: string;
  x: number;
  y: number;
  below: boolean;
}

function place(element: HTMLElement): Hint {
  const box = element.getBoundingClientRect();
  const below = box.top < ROOM_ABOVE;
  return {
    text: element.dataset.hint ?? '',
    x: Math.max(EDGE, Math.min(window.innerWidth - EDGE, box.left + box.width / 2)),
    y: below ? box.bottom + GAP : box.top - GAP,
    below,
  };
}

export function Hints() {
  const [hint, setHint] = useState<Hint | null>(null);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    let current: HTMLElement | null = null;
    let used: HTMLElement | null = null;
    let shown = false;
    let hiddenAt = 0;

    const hide = () => {
      clearTimeout(timer);
      if (shown) hiddenAt = performance.now();
      shown = false;
      current = null;
      setHint(null);
    };
    const consider = (target: EventTarget | null, wait: number) => {
      const found = target instanceof Element ? target.closest<HTMLElement>('[data-hint]') : null;
      if (found !== used) used = null;
      if (found === current || (found && found === used)) return;
      hide();
      if (!found) return;
      current = found;
      timer = setTimeout(() => {
        if (!found.isConnected) return;
        shown = true;
        setHint(place(found));
      }, wait);
    };
    const onOver = (event: PointerEvent) =>
      consider(event.target, performance.now() - hiddenAt < STILL_WARM ? 0 : WAIT);
    const onFocus = (event: FocusEvent) => {
      if (event.target instanceof Element && event.target.matches(':focus-visible')) {
        consider(event.target, WAIT);
      }
    };
    const onUse = () => {
      const last = current;
      hide();
      hiddenAt = 0;
      used = last;
    };

    window.addEventListener('pointerover', onOver, { passive: true });
    window.addEventListener('focusin', onFocus);
    window.addEventListener('pointerdown', onUse, { capture: true, passive: true });
    window.addEventListener('keydown', onUse, true);
    window.addEventListener('wheel', onUse, { passive: true });
    window.addEventListener('blur', hide);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('pointerover', onOver);
      window.removeEventListener('focusin', onFocus);
      window.removeEventListener('pointerdown', onUse, true);
      window.removeEventListener('keydown', onUse, true);
      window.removeEventListener('wheel', onUse);
      window.removeEventListener('blur', hide);
    };
  }, []);

  if (!hint) return null;
  return (
    <div
      aria-hidden="true"
      className="pointer-events-none fixed top-0 left-0 z-70 w-max"
      style={{
        transform: `translate(${hint.x}px, ${hint.y}px) translate(-50%, ${hint.below ? '0' : '-100%'})`,
      }}
    >
      <div key={`${hint.x} ${hint.y}`} className="hint rounded-full bg-high px-3 py-1 text-xs">
        {hint.text}
      </div>
    </div>
  );
}
