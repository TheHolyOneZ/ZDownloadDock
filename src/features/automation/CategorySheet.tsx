import { type FormEvent, useId, useRef, useState } from 'react';
import { ask, commands } from '@/lib/backend';
import type { CategoryPlan } from '@/lib/bindings';
import { TEMPLATES, templatePlan } from '@/lib/order';
import { Button } from '@/ui/Button';
import { CATEGORY_ICONS, CategoryIcon } from '@/ui/CategoryIcon';
import { CONTROL, Field } from '@/ui/Entry';
import { TextWithWords } from '@/ui/PathField';
import { Choice } from '@/ui/Segmented';
import { Sheet } from '@/ui/Sheet';
import { WordsField } from '@/ui/WordsField';
import type { Draft } from './Automation';

const FOLDER_WORDS = ['site', 'type', 'year', 'month'];

type Extract = 'usual' | 'yes' | 'no';

function CategoryForm({ draft, onDone }: { draft: Draft<CategoryPlan>; onDone: () => void }) {
  const [plan, setPlan] = useState(draft.plan);
  const [problem, setProblem] = useState<string | null>(null);
  const [nameId, folderId, endingsId, sitesId] = [useId(), useId(), useId(), useId()];
  const update = (change: Partial<CategoryPlan>) => {
    setPlan((current) => ({ ...current, ...change }));
    setProblem(null);
  };
  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    try {
      await ask(commands.saveCategory(draft.id, plan));
      onDone();
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
  };
  const extract: Extract = plan.extract === null ? 'usual' : plan.extract ? 'yes' : 'no';
  return (
    <form onSubmit={onSubmit} className="grid gap-4.5">
      {draft.id === null && plan.name === '' && (
        <div className="flex flex-wrap gap-1.5">
          {TEMPLATES.map((template) => (
            <button
              key={template.name}
              type="button"
              onClick={() => update(templatePlan(template))}
              className="pressable flex h-7 items-center gap-1.5 rounded-full border border-high px-2.5 text-muted hover:bg-high hover:text-text"
            >
              <CategoryIcon name={template.icon} size={13} />
              {template.name}
            </button>
          ))}
        </div>
      )}
      <Field label="Name" id={nameId}>
        <input
          id={nameId}
          value={plan.name}
          onChange={(event) => update({ name: event.target.value })}
          autoComplete="off"
          className={CONTROL}
        />
      </Field>
      <fieldset aria-label="Icon" className="flex flex-wrap gap-1">
        {Object.keys(CATEGORY_ICONS).map((icon) => (
          <button
            key={icon}
            type="button"
            aria-label={icon}
            aria-pressed={plan.icon === icon}
            onClick={() => update({ icon })}
            className={`pressable grid size-8.5 place-items-center rounded-full ${
              plan.icon === icon ? 'bg-ink text-on-ink' : 'text-muted hover:bg-high hover:text-text'
            }`}
          >
            <CategoryIcon name={icon} />
          </button>
        ))}
      </fieldset>
      <Field
        label="Folder"
        id={folderId}
        hint="A name like Video makes a folder inside your usual download folder. Empty means the usual folder itself."
      >
        <TextWithWords
          id={folderId}
          label="Folder"
          value={plan.folder ?? ''}
          onChange={(folder) => update({ folder: folder || null })}
          words={FOLDER_WORDS}
          placeholder="Usual folder"
          folder
        />
      </Field>
      <Field label="Catches files ending in" id={endingsId}>
        <WordsField
          id={endingsId}
          label="File endings"
          words={plan.endings}
          onChange={(endings) => update({ endings })}
          placeholder="mkv mp4"
        />
      </Field>
      <Field
        label="Only from these websites"
        id={sitesId}
        hint="Empty means from everywhere. With no endings, everything from these websites is caught."
      >
        <WordsField
          id={sitesId}
          label="Websites"
          words={plan.sites}
          onChange={(sites) => update({ sites })}
          placeholder="example.org"
        />
      </Field>
      <Choice
        label="Extract archives"
        value={extract}
        options={[
          { value: 'usual', label: 'As in Settings' },
          { value: 'yes', label: 'Yes' },
          { value: 'no', label: 'No' },
        ]}
        onChange={(next) => update({ extract: next === 'usual' ? null : next === 'yes' })}
      />
      {problem && (
        <p role="alert" className="text-fail">
          {problem}
        </p>
      )}
      <div className="flex justify-end">
        <Button type="submit" tone="main" disabled={!plan.name.trim()}>
          Save
        </Button>
      </div>
    </form>
  );
}

export function CategorySheet({
  draft,
  onClose,
}: {
  draft: Draft<CategoryPlan> | null;
  onClose: () => void;
}) {
  const last = useRef(draft);
  if (draft) last.current = draft;
  const shown = last.current;
  if (!shown) return null;
  return (
    <Sheet
      title={shown.id === null ? 'New category' : 'Edit category'}
      open={draft !== null}
      onClose={onClose}
    >
      <CategoryForm key={`${shown.id} ${draft !== null}`} draft={shown} onDone={onClose} />
    </Sheet>
  );
}
