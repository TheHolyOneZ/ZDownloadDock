import { DotsThree } from '@phosphor-icons/react';
import { type MouseEvent, memo } from 'react';
import type { Download } from '@/lib/bindings';
import { useMoments } from '@/lib/moments';
import { useDock } from '@/lib/store';
import { IconButton } from '@/ui/IconButton';
import { Cells, COLUMNS } from './Cells';

export const ROW_HEIGHT = 42;

interface DownloadRowProps {
  download: Download;
  selected: boolean;
  onSelect: (id: number, event?: MouseEvent) => void;
}

function openMenu(event: MouseEvent<HTMLButtonElement>) {
  const box = event.currentTarget.getBoundingClientRect();
  event.currentTarget.dispatchEvent(
    new window.MouseEvent('contextmenu', {
      bubbles: true,
      cancelable: true,
      clientX: box.left,
      clientY: box.bottom,
    }),
  );
}

export const DownloadRow = memo(function DownloadRow({
  download,
  selected,
  onSelect,
}: DownloadRowProps) {
  const fresh = useMoments((state) => state.finished.has(download.id));
  return (
    <div
      id={`download-${download.id}`}
      role="option"
      aria-selected={selected}
      tabIndex={-1}
      onMouseDown={(event) => onSelect(download.id, event)}
      onDoubleClick={() => useDock.getState().showDetails(true)}
      className={`row-line group relative h-full outline-none rounded-[0.7rem] transition-colors duration-100 ${COLUMNS} ${
        selected ? 'bg-high' : 'hover:bg-raised'
      } ${fresh ? 'just-done' : ''}`}
    >
      <Cells
        download={download}
        name={
          <span className="truncate font-semibold" title={download.name}>
            {download.name}
          </span>
        }
        more={
          <IconButton
            label="More"
            icon={<DotsThree size={18} weight="bold" />}
            onClick={openMenu}
            className="opacity-0 group-hover:opacity-100 group-aria-selected:opacity-100 focus-visible:opacity-100"
          />
        }
      />
    </div>
  );
});
