import type { ComponentPropsWithRef } from 'react';

interface ButtonProps extends ComponentPropsWithRef<'button'> {
  tone?: 'main' | 'quiet';
}

const TONES = {
  main: 'bg-ink font-semibold text-on-ink hover:opacity-88',
  quiet: 'bg-raised font-medium hover:bg-high',
} as const;

export function Button({ tone = 'quiet', className = '', type = 'button', ...rest }: ButtonProps) {
  return (
    <button
      type={type}
      className={`pressable flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-full px-4 whitespace-nowrap disabled:opacity-45 ${TONES[tone]} ${className}`}
      {...rest}
    />
  );
}
