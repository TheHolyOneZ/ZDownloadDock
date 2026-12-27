import { ContextMenu } from '@base-ui/react/context-menu';
import { CaretRight, Check } from '@phosphor-icons/react';
import type { ReactNode } from 'react';
import {
  canExtract,
  canPause,
  canResume,
  changeTags,
  copyLink,
  downloadAgain,
  extract,
  moveFiles,
  moveInQueue,
  needsAccess,
  pause,
  remove,
  resume,
  setCategory,
  setFavorite,
  setPriority,
  showInFolder,
  startNow,
  startsLater,
} from '@/lib/actions';
import type { Download, Priority } from '@/lib/bindings';
import { extractionOf, isLocked } from '@/lib/extractions';
import { count } from '@/lib/format';
import { useDock } from '@/lib/store';
import { useKnownTags } from './TagsPopup';

const ITEM =
  'flex h-8 items-center justify-between gap-6 rounded-[0.7rem] px-3 outline-none data-highlighted:bg-high data-popup-open:bg-high';
const POPUP =
  'sheet scroll-area max-h-(--available-height) overflow-y-auto rounded-[1.1rem] p-1.5 outline-none';
const MOST_TAGS = 12;

const PRIORITIES: readonly { value: Priority; label: string }[] = [
  { value: 'high', label: 'High' },
  { value: 'normal', label: 'Normal' },
  { value: 'low', label: 'Low' },
];

function Item({
  children,
  onClick,
  keys,
}: {
  children: ReactNode;
  onClick: () => void;
  keys?: string;
}) {
  return (
    <ContextMenu.Item className={ITEM} onClick={onClick}>
      <span>{children}</span>
      {keys && <kbd className="font-body text-sm text-muted">{keys}</kbd>}
    </ContextMenu.Item>
  );
}

const Line = () => <ContextMenu.Separator className="mx-3 my-1 h-px bg-high" />;

function Submenu({ label, children }: { label: string; children: ReactNode }) {
  return (
    <ContextMenu.SubmenuRoot>
      <ContextMenu.SubmenuTrigger className={ITEM}>
        {label}
        <CaretRight size={13} className="text-muted" />
      </ContextMenu.SubmenuTrigger>
      <ContextMenu.Portal>
        <ContextMenu.Positioner className="z-50 outline-none" sideOffset={4} collisionPadding={12}>
          <ContextMenu.Popup className={`${POPUP} max-w-64 min-w-40`}>{children}</ContextMenu.Popup>
        </ContextMenu.Positioner>
      </ContextMenu.Portal>
    </ContextMenu.SubmenuRoot>
  );
}

function Radios<T extends string | number>({
  value,
  options,
  onChange,
}: {
  value: T | undefined;
  options: readonly { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <ContextMenu.RadioGroup value={value} onValueChange={(next: T) => onChange(next)}>
      {options.map((option) => (
        <ContextMenu.RadioItem
          key={option.value}
          value={option.value}
          closeOnClick
          className={ITEM}
        >
          <span className="truncate">{option.label}</span>
          <ContextMenu.RadioItemIndicator>
            <Check size={14} weight="bold" />
          </ContextMenu.RadioItemIndicator>
        </ContextMenu.RadioItem>
      ))}
    </ContextMenu.RadioGroup>
  );
}

function shared<T>(downloads: readonly Download[], read: (download: Download) => T): T | undefined {
  const [first] = downloads;
  if (!first) return undefined;
  const value = read(first);
  return downloads.every((download) => read(download) === value) ? value : undefined;
}

function Sorting({ downloads }: { downloads: readonly Download[] }) {
  const categories = useDock((state) => state.order.categories);
  const openAutomation = useDock((state) => state.openAutomation);
  const tags = useKnownTags().slice(0, MOST_TAGS);
  return (
    <>
      <Submenu label="Category">
        <Radios
          value={shared(downloads, ({ category }) => category ?? 0)}
          options={[
            ...categories.map(({ id, plan }) => ({ value: id, label: plan.name })),
            { value: 0, label: 'None' },
          ]}
          onChange={(id) => setCategory(downloads, id || null)}
        />
        <Line />
        <Item onClick={() => openAutomation('categories')}>Edit categories</Item>
      </Submenu>
      {tags.length > 0 && (
        <Submenu label="Tags">
          {tags.map((tag) => {
            const all = downloads.every((download) => download.tags.includes(tag));
            return (
              <ContextMenu.CheckboxItem
                key={tag}
                checked={all}
                onCheckedChange={(on) =>
                  on ? changeTags(downloads, [tag], []) : changeTags(downloads, [], [tag])
                }
                className={ITEM}
              >
                <span className="truncate">{tag}</span>
                <ContextMenu.CheckboxItemIndicator>
                  <Check size={14} weight="bold" />
                </ContextMenu.CheckboxItemIndicator>
              </ContextMenu.CheckboxItem>
            );
          })}
        </Submenu>
      )}
      <Item onClick={() => moveFiles(downloads)}>Move to folder</Item>
    </>
  );
}

function Queue({ downloads }: { downloads: readonly Download[] }) {
  return (
    <>
      <Line />
      <Item onClick={() => moveInQueue(downloads, true)}>Move to the front</Item>
      <Item onClick={() => moveInQueue(downloads, false)}>Move to the back</Item>
      <Submenu label="Priority">
        <Radios
          value={shared(downloads, ({ priority }) => priority)}
          options={PRIORITIES}
          onChange={(priority) => setPriority(downloads, priority)}
        />
      </Submenu>
    </>
  );
}

function isFinished({ status }: Download): boolean {
  return status === 'completed' || status === 'seeding';
}

function Removal({ downloads }: { downloads: readonly Download[] }) {
  return (
    <>
      <Line />
      <Item onClick={() => remove(downloads)} keys="Del">
        Remove from list
      </Item>
      {downloads.some(isFinished) && (
        <Item onClick={() => remove(downloads, true)} keys="Shift Del">
          {downloads.length === 1 ? 'Delete the file too' : 'Delete the files too'}
        </Item>
      )}
    </>
  );
}

function ManyMenu({ downloads }: { downloads: readonly Download[] }) {
  const pausable = downloads.filter(canPause);
  const resumable = downloads.filter(canResume);
  const open = downloads.filter((download) => !isFinished(download));
  return (
    <>
      <p className="px-3 pt-1 pb-1.5 text-xs text-faint">{count(downloads.length)} selected</p>
      {pausable.length > 0 && (
        <Item onClick={() => pause(pausable)} keys="Space">
          Pause
        </Item>
      )}
      {resumable.length > 0 && <Item onClick={() => resume(resumable)}>Resume</Item>}
      <Sorting downloads={downloads} />
      {open.length > 0 && <Queue downloads={open} />}
      <Removal downloads={downloads} />
    </>
  );
}

function OneMenu({ download }: { download: Download }) {
  const extraction = useDock((state) => extractionOf(state.unpacking, download));
  const setAsking = useDock((state) => state.setAsking);
  const setUnlocking = useDock((state) => state.setUnlocking);
  const setRenaming = useDock((state) => state.setRenaming);
  const showDetails = useDock((state) => state.showDetails);
  const seeding = download.status === 'seeding';
  const finished = isFinished(download);
  const twice = download.failure?.kind === 'duplicate';

  return (
    <>
      {needsAccess(download) && (
        <Item onClick={() => setAsking(download.id)}>
          {download.failure?.kind === 'login_needed' ? 'Log in' : 'Check the server'}
        </Item>
      )}
      {startsLater(download) && <Item onClick={() => startNow(download)}>Start now</Item>}
      {twice && <Item onClick={() => downloadAgain(download)}>Download anyway</Item>}
      {canPause(download) && (
        <Item onClick={() => pause([download])} keys="Space">
          {seeding ? 'Stop seeding' : 'Pause'}
        </Item>
      )}
      {canResume(download) && !needsAccess(download) && !twice && (
        <Item onClick={() => resume([download])} keys="Space">
          {download.status === 'failed' ? 'Try again' : 'Resume'}
        </Item>
      )}
      {finished && <Item onClick={() => showInFolder(download)}>Show in folder</Item>}
      {extraction && isLocked(extraction) ? (
        <Item onClick={() => setUnlocking(extraction.id)}>Enter the password</Item>
      ) : (
        canExtract(download) && (
          <Item onClick={() => extract(download)}>
            {extraction?.state === 'done' ? 'Extract again' : 'Extract'}
          </Item>
        )
      )}
      <Item onClick={() => showDetails(true)} keys="Enter">
        Details
      </Item>
      <Item onClick={() => copyLink(download)}>Copy link</Item>
      <Line />
      <Sorting downloads={[download]} />
      {download.kind !== 'torrent' && (
        <Item onClick={() => setRenaming(download.id)} keys="F2">
          Rename
        </Item>
      )}
      <Item onClick={() => setFavorite(download, !download.favorite)}>
        {download.favorite ? 'Remove from favorites' : 'Add to favorites'}
      </Item>
      {!finished && <Queue downloads={[download]} />}
      <Removal downloads={[download]} />
    </>
  );
}

export function DownloadMenu({ downloads }: { downloads: readonly Download[] }) {
  const [first] = downloads;
  if (!first) return null;
  return (
    <ContextMenu.Portal>
      <ContextMenu.Positioner className="z-50 outline-none" collisionPadding={12}>
        <ContextMenu.Popup className={`${POPUP} min-w-60`}>
          {downloads.length === 1 ? (
            <OneMenu download={first} />
          ) : (
            <ManyMenu downloads={downloads} />
          )}
        </ContextMenu.Popup>
      </ContextMenu.Positioner>
    </ContextMenu.Portal>
  );
}
