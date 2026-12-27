const PICTURE = [
  '....#....',
  '....#....',
  '....#....',
  '..#.#.#..',
  '...###...',
  '....#....',
  '#.......#',
  '#.......#',
  '#########',
];

const DOTS = PICTURE.flatMap((line, row) =>
  [...line].map((mark, column) => ({ key: `${row}-${column}`, row, on: mark === '#' })),
);

export function DotArrow({ size = 12 }: { size?: number }) {
  return (
    <div
      aria-hidden="true"
      className="grid w-fit"
      style={{ gridTemplateColumns: `repeat(9, ${size}px)`, gap: Math.round(size * 0.32) }}
    >
      {DOTS.map(({ key, row, on }) => (
        <span
          key={key}
          className={`rounded-full ${on ? 'fall bg-ink' : 'bg-(--empty)'}`}
          style={{ width: size, height: size, '--order': row } as React.CSSProperties}
        />
      ))}
    </div>
  );
}
