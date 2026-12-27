import { ArrowCounterClockwise } from '@phosphor-icons/react';
import { useKnownTags } from '@/features/downloads/TagsPopup';
import { changeTags, setCategory, undoBatch } from '@/lib/actions';
import type { Activity, Download } from '@/lib/bindings';
import { describeChange, list } from '@/lib/order';
import { useDock } from '@/lib/store';
import { IconButton } from '@/ui/IconButton';
import { Picker } from '@/ui/Picker';
import { WordsField } from '@/ui/WordsField';

const NONE = '0';
const COMMAS = /[,;\n]+/;
const SHOWN = 4;

export function OrderPart({
  download,
  activity,
}: {
  download: Download;
  activity: readonly Activity[];
}) {
  const order = useDock((state) => state.order);
  const known = useKnownTags();
  const { categories } = order;
  return (
    <div className="grid gap-3.5 border-t border-line pt-5">
      {categories.length > 0 && (
        <div className="flex items-center justify-between gap-3">
          <span className="font-medium">Category</span>
          <div className="rounded-full bg-raised">
            <Picker
              label="Category"
              value={String(download.category ?? NONE)}
              options={[
                { value: NONE, label: 'None' },
                ...categories.map(({ id, plan }) => ({ value: String(id), label: plan.name })),
              ]}
              onChange={(id) => setCategory([download], id === NONE ? null : Number(id))}
            />
          </div>
        </div>
      )}
      <div className="grid gap-1.5">
        <span className="font-medium">Tags</span>
        <WordsField
          label="Tags"
          words={download.tags}
          onChange={(next) =>
            changeTags(
              [download],
              next.filter((tag) => !download.tags.includes(tag)),
              download.tags.filter((tag) => !next.includes(tag)),
            )
          }
          placeholder="Tag, then Enter"
          separators={COMMAS}
          suggestions={known}
        />
      </div>
      {activity.length > 0 && (
        <div className="grid gap-1.5">
          <span className="font-medium">What was changed</span>
          <ul className="grid gap-1.5">
            {activity.slice(0, SHOWN).map((entry) => (
              <li key={entry.id} className="flex items-start gap-2">
                <div
                  className={`min-w-0 flex-1 text-sm text-muted ${entry.undoneAt === null ? '' : 'line-through'}`}
                >
                  <p className="text-text">
                    {entry.because.length > 0 ? list(entry.because, 'and') : 'By you'}
                  </p>
                  {entry.changes.map((change) => (
                    <p key={change.what} className="[overflow-wrap:anywhere]">
                      {describeChange(change, order)}
                    </p>
                  ))}
                </div>
                {entry.undoneAt === null && (
                  <IconButton
                    label="Undo"
                    icon={<ArrowCounterClockwise size={14} />}
                    onClick={() => undoBatch(entry.batch)}
                  />
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}
