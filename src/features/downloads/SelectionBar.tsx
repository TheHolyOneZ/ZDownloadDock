import { FolderSimple, Pause, Play, SquaresFour, Tag, Trash, X } from '@phosphor-icons/react';
import { AnimatePresence, motion } from 'motion/react';
import type { ReactElement } from 'react';
import { canPause, canResume, moveFiles, pause, remove, resume, setCategory } from '@/lib/actions';
import type { Download } from '@/lib/bindings';
import { bytes, count } from '@/lib/format';
import { useDock } from '@/lib/store';
import { CategoryIcon } from '@/ui/CategoryIcon';
import { IconButton } from '@/ui/IconButton';
import { Popup } from '@/ui/Popup';
import { TagsPopup } from './TagsPopup';

function CategoryPopup({
  downloads,
  trigger,
}: {
  downloads: readonly Download[];
  trigger: ReactElement;
}) {
  const categories = useDock((state) => state.order.categories);
  const openAutomation = useDock((state) => state.openAutomation);
  return (
    <Popup trigger={trigger} side="top" align="center" className="w-56">
      {categories.map(({ id, plan }) => (
        <button
          key={id}
          type="button"
          onClick={() => setCategory(downloads, id)}
          className="pressable flex h-8 w-full items-center gap-2.5 rounded-[0.7rem] px-3 text-left hover:bg-high"
        >
          <CategoryIcon name={plan.icon} size={15} />
          <span className="min-w-0 flex-1 truncate">{plan.name}</span>
        </button>
      ))}
      <button
        type="button"
        onClick={() =>
          categories.length === 0 ? openAutomation('categories') : setCategory(downloads, null)
        }
        className="pressable flex h-8 w-full items-center rounded-[0.7rem] px-3 text-left text-muted hover:bg-high hover:text-text"
      >
        {categories.length === 0 ? 'Make a category' : 'No category'}
      </button>
    </Popup>
  );
}

export function SelectionBar({ downloads }: { downloads: readonly Download[] }) {
  const open = downloads.length > 1;
  const pausable = downloads.filter(canPause);
  const resumable = downloads.filter(canResume);
  const size = downloads.reduce((sum, download) => sum + (download.totalBytes ?? 0), 0);
  const selected = useDock((state) => state.selected);
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          role="toolbar"
          aria-label="Selected downloads"
          initial={{ y: 72, opacity: 0 }}
          animate={{ y: 0, opacity: 1 }}
          exit={{ y: 72, opacity: 0 }}
          transition={{ type: 'spring', stiffness: 480, damping: 38 }}
          className="absolute bottom-4 left-1/2 z-10 flex h-12 -translate-x-1/2 items-center gap-0.5 rounded-full border border-high bg-raised pr-2 pl-5 shadow-(--drop)"
          style={{ x: '-50%', translate: 'none' }}
        >
          <span className="figure mr-3 whitespace-nowrap">
            <span className="font-semibold">{count(downloads.length)} selected</span>
            <span className="text-muted @max-[46rem]:hidden"> {bytes(size)}</span>
          </span>
          {pausable.length > 0 && (
            <IconButton
              label="Pause"
              icon={<Pause size={15} weight="fill" />}
              onClick={() => pause(pausable)}
            />
          )}
          {resumable.length > 0 && (
            <IconButton
              label="Resume"
              icon={<Play size={15} weight="fill" />}
              onClick={() => resume(resumable)}
            />
          )}
          <CategoryPopup
            downloads={downloads}
            trigger={<IconButton label="Category" icon={<SquaresFour size={17} />} />}
          />
          <TagsPopup
            downloads={downloads}
            side="top"
            trigger={<IconButton label="Tags" icon={<Tag size={17} />} />}
          />
          <IconButton
            label="Move to another folder"
            icon={<FolderSimple size={17} />}
            onClick={() => moveFiles(downloads)}
          />
          <IconButton
            label="Remove from list"
            icon={<Trash size={17} />}
            onClick={() => remove(downloads)}
          />
          <span className="mx-1.5 h-5 w-px bg-high" />
          <IconButton
            label="Select nothing"
            icon={<X size={15} />}
            onClick={() => useDock.getState().select(selected)}
          />
        </motion.div>
      )}
    </AnimatePresence>
  );
}
