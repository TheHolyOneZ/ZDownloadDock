import { Toast } from '@base-ui/react/toast';
import { X } from '@phosphor-icons/react';
import { useDock } from '@/lib/store';

export function Notices() {
  const { toasts } = Toast.useToastManager();
  const raised = useDock((state) => state.page === 'downloads' && state.chosen.size > 1);
  return (
    <Toast.Portal>
      <Toast.Viewport
        className={`fixed left-1/2 z-50 flex w-88 -translate-x-1/2 flex-col gap-2 transition-[bottom] duration-200 ${raised ? 'bottom-23' : 'bottom-6'}`}
      >
        {toasts.map((toast) => (
          <Toast.Root
            key={toast.id}
            toast={toast}
            className="sheet flex items-center gap-3 rounded-[1.25rem] py-3 pr-2.5 pl-4.5 data-limited:hidden"
          >
            <div className="min-w-0 flex-1">
              <Toast.Title
                className={`line-clamp-2 font-medium [overflow-wrap:anywhere] ${toast.type === 'problem' ? 'text-fail' : ''}`}
              />
              <Toast.Description className="line-clamp-3 text-sm text-muted [overflow-wrap:anywhere]" />
            </div>
            <Toast.Action className="pressable h-8 shrink-0 rounded-full bg-high px-3 font-medium hover:bg-line" />
            <Toast.Close
              aria-label="Dismiss"
              className="pressable grid size-7 shrink-0 place-items-center rounded-full text-muted hover:bg-high hover:text-text"
            >
              <X size={14} />
            </Toast.Close>
          </Toast.Root>
        ))}
      </Toast.Viewport>
    </Toast.Portal>
  );
}
