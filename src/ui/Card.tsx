import type { CSSProperties, HTMLAttributes, ReactNode } from 'react';

interface CardProps extends Omit<HTMLAttributes<HTMLElement>, 'title'> {
  title?: ReactNode;
  label?: string;
  order?: number;
  aside?: ReactNode;
  table?: boolean;
}

export function Card({
  title,
  label,
  order = 0,
  aside,
  table = false,
  className = '',
  children,
  style,
  ...rest
}: CardProps) {
  return (
    <section
      aria-label={label ?? (typeof title === 'string' ? title : undefined)}
      style={{ '--order': order, ...style } as CSSProperties}
      className={`rise min-w-0 rounded-card bg-card ${table ? '@container px-2 pt-5 pb-2.5' : 'p-5'} ${className}`}
      {...rest}
    >
      {title && (
        <div
          className={`mb-3.5 flex min-h-5 shrink-0 items-center justify-between gap-3 ${table ? 'px-3' : ''}`}
        >
          <h2 className="truncate text-lg font-semibold">{title}</h2>
          {aside}
        </div>
      )}
      {children}
    </section>
  );
}
