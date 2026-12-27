import { Popover } from '@base-ui/react/popover';
import type { ReactElement, ReactNode } from 'react';

interface PopupProps {
  trigger: ReactElement;
  title?: string;
  side?: 'top' | 'bottom';
  align?: 'start' | 'center' | 'end';
  className?: string;
  children: ReactNode;
}

export function Popup({
  trigger,
  title,
  side = 'bottom',
  align = 'end',
  className = 'w-72',
  children,
}: PopupProps) {
  return (
    <Popover.Root>
      <Popover.Trigger render={trigger} />
      <Popover.Portal>
        <Popover.Positioner
          side={side}
          align={align}
          sideOffset={8}
          collisionPadding={12}
          className="z-50"
        >
          <Popover.Popup
            className={`sheet scroll-area max-h-(--available-height) max-w-[calc(100vw-1.5rem)] overflow-y-auto rounded-card p-2 outline-none ${className}`}
          >
            {title && (
              <Popover.Title className="px-3 pt-2 pb-1.5 text-base font-semibold">
                {title}
              </Popover.Title>
            )}
            {children}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
