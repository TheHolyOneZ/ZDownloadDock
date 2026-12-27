import type { ComponentPropsWithRef, ReactElement } from 'react';

interface IconButtonProps extends ComponentPropsWithRef<'button'> {
  label: string;
  icon: ReactElement;
}

export function IconButton({ label, icon, className = '', ...rest }: IconButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      data-hint={label}
      className={`pressable grid size-8 shrink-0 place-items-center rounded-full text-muted hover:bg-high hover:text-text ${className}`}
      {...rest}
    >
      {icon}
    </button>
  );
}
