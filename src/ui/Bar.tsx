interface BarProps {
  share: number | null;
  tone?: string;
  moving?: boolean;
}

export function Bar({ share, tone = 'bg-ink', moving = false }: BarProps) {
  return (
    <span aria-hidden="true" className="block h-[5px] w-full overflow-hidden rounded-full bg-line">
      {share === null ? (
        moving && <span className={`searching block h-full w-1/4 rounded-full ${tone}`} />
      ) : (
        <span
          className={`block h-full rounded-full ${tone} ${moving ? 'transition-transform duration-500 ease-linear' : ''}`}
          style={{ transform: `translateX(${Math.min(1, share) * 100 - 100}%)` }}
        />
      )}
    </span>
  );
}
