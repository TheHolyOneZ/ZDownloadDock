import { Dialog } from '@base-ui/react/dialog';
import { X } from '@phosphor-icons/react';
import { type ReactNode, useRef } from 'react';

interface SheetProps {
  title: string;
  open: boolean;
  onClose: () => void;
  wide?: boolean;
  children: ReactNode;
}

export function Sheet({ title, open, onClose, wide = false, children }: SheetProps) {
  const popup = useRef<HTMLDivElement>(null);
  return (
    <Dialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="veil fixed inset-0 z-40" />
        <Dialog.Popup
          ref={popup}
          initialFocus={() =>
            popup.current?.querySelector<HTMLElement>('input:not([type=checkbox]), textarea') ??
            true
          }
          className={`sheet fixed top-1/2 left-1/2 z-40 max-h-[calc(100vh-3rem)] -translate-1/2 scroll-area overflow-y-auto rounded-card bg-card! p-6 ${
            wide ? 'w-[min(38rem,calc(100vw-3rem))]' : 'w-[min(29rem,calc(100vw-3rem))]'
          }`}
        >
          <div className="mb-3 flex items-start justify-between gap-4">
            <Dialog.Title className="min-w-0 text-xl font-semibold break-words">
              {title}
            </Dialog.Title>
            <Dialog.Close
              aria-label="Close"
              className="pressable -mt-1 -mr-1 grid size-8 shrink-0 place-items-center rounded-full text-muted hover:bg-high hover:text-text"
            >
              <X size={16} />
            </Dialog.Close>
          </div>
          {children}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
