import { FolderSimple, SquaresFour, Tag, X } from '@phosphor-icons/react';
import { useKnownTags } from '@/features/downloads/TagsPopup';
import { commands } from '@/lib/backend';
import type { Wishes } from '@/lib/bindings';
import { useDock } from '@/lib/store';
import { Check } from '@/ui/Check';
import { Picker } from '@/ui/Picker';
import { Popup } from '@/ui/Popup';
import { WordsField } from '@/ui/WordsField';

const AUTOMATIC = '0';
const COMMAS = /[,;\n]+/;

export function AddOptions({
  wishes,
  onChange,
}: {
  wishes: Wishes;
  onChange: (change: Partial<Wishes>) => void;
}) {
  const categories = useDock((state) => state.order.categories);
  const { rules } = useDock((state) => state.order);
  const usual = useDock((state) => state.settings?.downloadDirectory ?? state.folder);
  const known = useKnownTags();
  const { folder = null, category = null, tags = [], paused = false } = wishes;
  const sorts = categories.length > 0 || rules.length > 0;
  const choose = async () => {
    const chosen = await commands.chooseFolder();
    if (chosen) onChange({ folder: chosen });
  };
  return (
    <div className="grid gap-2.5">
      <div className="flex items-center gap-1 rounded-[1.125rem] bg-raised pr-1 pl-3.5">
        <FolderSimple size={16} className="shrink-0 text-muted" />
        <button
          type="button"
          onClick={() => void choose()}
          title={folder ?? usual}
          className="h-9 min-w-0 flex-1 truncate px-2 text-left"
        >
          {folder ?? usual}
          {!folder && sorts && <span className="text-muted">, or by rule</span>}
        </button>
        {folder ? (
          <button
            type="button"
            aria-label="Use the usual folder"
            data-hint="Use the usual folder"
            onClick={() => onChange({ folder: null })}
            className="pressable grid size-7 shrink-0 place-items-center rounded-full text-muted hover:bg-high hover:text-text"
          >
            <X size={13} />
          </button>
        ) : (
          <button
            type="button"
            onClick={() => void choose()}
            className="pressable h-7 shrink-0 rounded-full px-3 font-medium hover:bg-high"
          >
            Change
          </button>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {categories.length > 0 && (
          <div className="flex items-center rounded-full bg-raised pl-3">
            <SquaresFour size={15} className="text-muted" />
            <Picker
              label="Category"
              value={String(category ?? AUTOMATIC)}
              options={[
                { value: AUTOMATIC, label: 'Automatic' },
                ...categories.map(({ id, plan }) => ({ value: String(id), label: plan.name })),
              ]}
              onChange={(next) => onChange({ category: next === AUTOMATIC ? null : Number(next) })}
            />
          </div>
        )}
        <Popup
          align="start"
          className="w-72"
          title="Tags"
          trigger={
            <button
              type="button"
              className="pressable flex h-8 max-w-52 items-center gap-2 rounded-full bg-raised px-3 font-medium hover:bg-high"
            >
              <Tag size={15} className="shrink-0 text-muted" />
              <span className="truncate">{tags.length > 0 ? tags.join(', ') : 'Tags'}</span>
            </button>
          }
        >
          <div className="p-1.5">
            <WordsField
              label="Tags"
              words={tags}
              onChange={(next) => onChange({ tags: next })}
              placeholder="Tag, then Enter"
              separators={COMMAS}
              suggestions={known}
            />
          </div>
        </Popup>
        <div className="ml-auto">
          <Check
            label="Start later"
            checked={paused}
            onChange={(next) => onChange({ paused: next })}
          />
        </div>
      </div>
    </div>
  );
}
