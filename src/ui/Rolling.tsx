import { animate } from 'motion/react';
import { useEffect, useRef } from 'react';

interface RollingProps {
  value: number;
  show: (value: number) => string;
  unitClass?: string;
}

function split(text: string): [string, string] {
  const at = text.lastIndexOf(' ');
  return at < 0 ? [text, ''] : [text.slice(0, at), text.slice(at)];
}

export function Rolling({ value, show, unitClass = '' }: RollingProps) {
  const number = useRef<HTMLSpanElement>(null);
  const unit = useRef<HTMLSpanElement>(null);
  const shown = useRef(value);
  const first = useRef(split(show(value)));
  const format = useRef(show);
  format.current = show;

  useEffect(() => {
    const write = (next: number) => {
      shown.current = next;
      const [amount, name] = split(format.current(next));
      if (number.current) number.current.textContent = amount;
      if (unit.current) unit.current.textContent = name;
    };
    if (document.documentElement.dataset.motion === 'still' || document.hidden) {
      write(value);
      return;
    }
    const run = animate(shown.current, value, {
      duration: 0.42,
      ease: [0.16, 1, 0.3, 1],
      onUpdate: write,
    });
    return () => run.stop();
  }, [value]);

  return (
    <>
      <span ref={number}>{first.current[0]}</span>
      <span ref={unit} className={unitClass}>
        {first.current[1]}
      </span>
    </>
  );
}
