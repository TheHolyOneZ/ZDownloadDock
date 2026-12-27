import { Plus, X } from '@phosphor-icons/react';
import { type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { useKnownTags } from '@/features/downloads/TagsPopup';
import { ask, commands } from '@/lib/backend';
import type {
  Action,
  Condition,
  DownloadKind,
  FileKind,
  Priority,
  Proposal,
  RulePlan,
  Test,
  TextMatch,
} from '@/lib/bindings';
import { readMegabytes, readWhole, showMegabytes } from '@/lib/entry';
import { plural } from '@/lib/format';
import { KIND_NAMES, KINDS } from '@/lib/kinds';
import { networkName } from '@/lib/networks';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { CONTROL, Field } from '@/ui/Entry';
import { IconButton } from '@/ui/IconButton';
import { TextWithWords } from '@/ui/PathField';
import { Picker, type PickerOption } from '@/ui/Picker';
import { Pills } from '@/ui/Pills';
import { Segmented } from '@/ui/Segmented';
import { Sheet } from '@/ui/Sheet';
import { WordsField } from '@/ui/WordsField';
import type { Draft } from './Automation';

const PREVIEW_AFTER = 350;
const NAMES_SHOWN = 3;
const FOLDER_WORDS = ['site', 'type', 'category', 'year', 'month', 'day', 'name'];
const NAME_WORDS = ['name', 'ending', 'site', 'year', 'month', 'day'];
const COMMAS = /[,;\n]+/;

type About = Test['about'];
type Does = Action['does'];

const ABOUT: readonly PickerOption<About>[] = [
  { value: 'ending', label: 'File ending' },
  { value: 'type', label: 'File type' },
  { value: 'name', label: 'Name' },
  { value: 'site', label: 'Website' },
  { value: 'link', label: 'Link' },
  { value: 'size', label: 'Size' },
  { value: 'source', label: 'Source' },
];

const FRESH_TESTS: Record<About, Test> = {
  ending: { about: 'ending', endings: [] },
  type: { about: 'type', kinds: [] },
  name: { about: 'name', how: 'contains', words: [] },
  site: { about: 'site', sites: [] },
  link: { about: 'link', how: 'contains', words: [] },
  size: { about: 'size', atLeast: null, atMost: null },
  source: { about: 'source', kinds: [] },
};

const IS: readonly PickerOption<'is' | 'not'>[] = [
  { value: 'is', label: 'is' },
  { value: 'not', label: 'is not' },
];

const TEXT_HOW: readonly PickerOption<`${TextMatch} ${'yes' | 'no'}`>[] = [
  { value: 'contains yes', label: 'contains' },
  { value: 'contains no', label: 'does not contain' },
  { value: 'begins yes', label: 'begins with' },
  { value: 'begins no', label: 'does not begin with' },
  { value: 'ends yes', label: 'ends with' },
  { value: 'ends no', label: 'does not end with' },
  { value: 'pattern yes', label: 'fits the pattern' },
  { value: 'pattern no', label: 'does not fit the pattern' },
];

const SOURCE_PILLS: readonly { value: DownloadKind; label: string }[] = [
  { value: 'http', label: 'Web' },
  { value: 'torrent', label: 'Torrent' },
  { value: 'stream', label: 'Video stream' },
  { value: 'ftp', label: 'FTP' },
  { value: 'sftp', label: 'SFTP' },
];

const KIND_PILLS: readonly { value: FileKind; label: string }[] = KINDS.map((kind) => ({
  value: kind,
  label: KIND_NAMES[kind],
}));

const DOES: readonly PickerOption<Does>[] = [
  { value: 'folder', label: 'Save in folder' },
  { value: 'category', label: 'Put into category' },
  { value: 'tags', label: 'Add tags' },
  { value: 'rename', label: 'Rename the file' },
  { value: 'extract', label: 'Extract it' },
  { value: 'extract_to', label: 'Extract into folder' },
  { value: 'remove_archive', label: 'After extracting' },
  { value: 'priority', label: 'Priority' },
  { value: 'speed_limit', label: 'Speed limit' },
  { value: 'connections', label: 'Connections' },
  { value: 'network', label: 'Network' },
  { value: 'pause', label: 'Pause it' },
];

function freshAction(does: Does): Action {
  switch (does) {
    case 'folder':
    case 'extract_to':
      return { does, path: '' };
    case 'category':
      return { does, id: 0 };
    case 'tags':
      return { does, tags: [] };
    case 'rename':
      return { does, to: '{name}' };
    case 'priority':
      return { does, priority: 'high' };
    case 'speed_limit':
      return { does, limit: 5_000_000 };
    case 'connections':
      return { does, most: 4 };
    case 'network':
      return { does, key: '' };
    case 'extract':
      return { does, extract: true };
    case 'remove_archive':
      return { does, remove: true };
    case 'pause':
      return { does };
  }
}

function NumberBox({
  label,
  value,
  show,
  read,
  onChange,
  placeholder,
}: {
  label: string;
  value: number | null;
  show: (value: number | null) => string;
  read: (text: string) => number | null | undefined;
  onChange: (value: number | null) => void;
  placeholder?: string;
}) {
  const [draft, setDraft] = useState(() => show(value));
  return (
    <input
      aria-label={label}
      value={draft}
      inputMode="decimal"
      onChange={(event) => {
        setDraft(event.target.value);
        const next = read(event.target.value);
        if (next !== undefined) onChange(next);
      }}
      aria-invalid={read(draft) === undefined}
      placeholder={placeholder}
      autoComplete="off"
      className={`${CONTROL} w-24`}
    />
  );
}

function TestValue({ test, onChange }: { test: Test; onChange: (test: Test) => void }) {
  switch (test.about) {
    case 'ending':
      return (
        <WordsField
          label="File endings"
          words={test.endings}
          onChange={(endings) => onChange({ ...test, endings })}
          placeholder="zip rar"
        />
      );
    case 'site':
      return (
        <WordsField
          label="Websites"
          words={test.sites}
          onChange={(sites) => onChange({ ...test, sites })}
          placeholder="example.org"
        />
      );
    case 'name':
    case 'link':
      return (
        <WordsField
          label="Text"
          words={test.words}
          onChange={(words) => onChange({ ...test, words })}
          placeholder={test.how === 'pattern' ? '*S??E??*' : 'Text, then Enter'}
          separators={COMMAS}
        />
      );
    case 'type':
      return (
        <Pills
          label="File types"
          options={KIND_PILLS}
          chosen={test.kinds}
          onChange={(kinds) => onChange({ ...test, kinds })}
        />
      );
    case 'source':
      return (
        <Pills
          label="Sources"
          options={SOURCE_PILLS}
          chosen={test.kinds}
          onChange={(kinds) => onChange({ ...test, kinds })}
        />
      );
    case 'size':
      return (
        <div className="flex flex-wrap items-center gap-2 text-muted">
          <NumberBox
            label="At least, in megabytes"
            value={test.atLeast}
            show={showMegabytes}
            read={readMegabytes}
            onChange={(atLeast) => onChange({ ...test, atLeast })}
            placeholder="0"
          />
          to
          <NumberBox
            label="At most, in megabytes"
            value={test.atMost}
            show={showMegabytes}
            read={readMegabytes}
            onChange={(atMost) => onChange({ ...test, atMost })}
            placeholder="any"
          />
          MB
        </div>
      );
  }
}

function Line({ children, onRemove }: { children: ReactNode; onRemove: (() => void) | null }) {
  return (
    <li className="rise flex items-start gap-2 rounded-[1.1rem] bg-ground/45 p-2">
      <div className="grid min-w-0 flex-1 gap-2">{children}</div>
      {onRemove && <IconButton label="Take it out" icon={<X size={14} />} onClick={onRemove} />}
    </li>
  );
}

function ConditionLine({
  condition: { not, test },
  onChange,
  onRemove,
}: {
  condition: Condition;
  onChange: (condition: Condition) => void;
  onRemove: (() => void) | null;
}) {
  const text = test.about === 'name' || test.about === 'link' ? test : null;
  return (
    <Line onRemove={onRemove}>
      <div className="flex flex-wrap items-center gap-1">
        <Picker
          label="What to look at"
          value={test.about}
          options={ABOUT}
          onChange={(about) => onChange({ not: false, test: FRESH_TESTS[about] })}
        />
        {text ? (
          <Picker
            label="How to compare"
            value={`${text.how} ${not ? 'no' : 'yes'}`}
            options={TEXT_HOW}
            onChange={(next) => {
              const [how, fits] = next.split(' ') as [TextMatch, 'yes' | 'no'];
              onChange({ not: fits === 'no', test: { ...text, how } });
            }}
          />
        ) : (
          <Picker
            label="How to compare"
            value={not ? 'not' : 'is'}
            options={IS}
            onChange={(next) => onChange({ not: next === 'not', test })}
          />
        )}
      </div>
      <div className="px-1 pb-1">
        <TestValue
          key={test.about}
          test={test}
          onChange={(next) => onChange({ not, test: next })}
        />
      </div>
    </Line>
  );
}

const PRIORITIES: readonly { value: Priority; label: string }[] = [
  { value: 'high', label: 'High' },
  { value: 'normal', label: 'Normal' },
  { value: 'low', label: 'Low' },
];

function ActionValue({ action, onChange }: { action: Action; onChange: (action: Action) => void }) {
  const categories = useDock((state) => state.order.categories);
  const { networks } = useDock((state) => state.networks);
  const known = useKnownTags();
  switch (action.does) {
    case 'folder':
    case 'extract_to':
      return (
        <TextWithWords
          label="Folder"
          value={action.path}
          onChange={(path) => onChange({ ...action, path })}
          words={FOLDER_WORDS}
          placeholder="Archives, or a full path"
          folder
        />
      );
    case 'rename':
      return (
        <TextWithWords
          label="New name"
          value={action.to}
          onChange={(to) => onChange({ ...action, to })}
          words={NAME_WORDS}
        />
      );
    case 'tags':
      return (
        <WordsField
          label="Tags"
          words={action.tags}
          onChange={(tags) => onChange({ ...action, tags })}
          placeholder="Tag, then Enter"
          separators={COMMAS}
          suggestions={known}
        />
      );
    case 'category':
      return categories.length === 0 ? (
        <p className="px-2 text-muted">Make a category first.</p>
      ) : (
        <div className="w-fit rounded-full bg-raised">
          <Picker
            label="Category"
            value={String(action.id)}
            options={[
              ...(categories.some(({ id }) => id === action.id)
                ? []
                : [{ value: String(action.id), label: 'Choose one' }]),
              ...categories.map(({ id, plan }) => ({ value: String(id), label: plan.name })),
            ]}
            onChange={(id) => onChange({ ...action, id: Number(id) })}
          />
        </div>
      );
    case 'network':
      return (
        <div className="w-fit rounded-full bg-raised">
          <Picker
            label="Network"
            value={action.key}
            options={[
              ...(networks.some(({ key }) => key === action.key)
                ? []
                : [{ value: action.key, label: action.key || 'Choose one' }]),
              ...networks.map((network) => ({
                value: network.key,
                label: networkName(network, networks),
              })),
            ]}
            onChange={(key) => onChange({ ...action, key })}
          />
        </div>
      );
    case 'priority':
      return (
        <Segmented
          label="Priority"
          value={action.priority}
          options={PRIORITIES}
          onChange={(priority) => onChange({ ...action, priority })}
        />
      );
    case 'extract':
      return (
        <Segmented
          label="Extract it"
          value={action.extract ? 'yes' : 'no'}
          options={[
            { value: 'yes', label: 'Yes' },
            { value: 'no', label: 'No' },
          ]}
          onChange={(next) => onChange({ ...action, extract: next === 'yes' })}
        />
      );
    case 'remove_archive':
      return (
        <Segmented
          label="After extracting"
          value={action.remove ? 'yes' : 'no'}
          options={[
            { value: 'yes', label: 'Delete the archive' },
            { value: 'no', label: 'Keep the archive' },
          ]}
          onChange={(next) => onChange({ ...action, remove: next === 'yes' })}
        />
      );
    case 'speed_limit':
      return (
        <div className="flex items-center gap-2 text-muted">
          <NumberBox
            label="Speed limit"
            value={action.limit}
            show={showMegabytes}
            read={(text) => readMegabytes(text) ?? undefined}
            onChange={(limit) => limit !== null && onChange({ ...action, limit })}
          />
          MB/s
        </div>
      );
    case 'connections':
      return (
        <NumberBox
          label="Connections"
          value={action.most}
          show={String}
          read={readWhole(1, 32)}
          onChange={(most) => most !== null && onChange({ ...action, most })}
        />
      );
    case 'pause':
      return <p className="px-2 text-muted">It waits until you start it.</p>;
  }
}

function useProposals(plan: RulePlan): { found: Proposal[] | null; problem: string | null } {
  const [result, setResult] = useState<{ found: Proposal[] | null; problem: string | null }>({
    found: null,
    problem: null,
  });
  useEffect(() => {
    let current = true;
    const timer = setTimeout(() => {
      const draft = { ...plan, name: plan.name.trim() || 'Draft' };
      ask(commands.tryRules({ which: 'draft', plan: draft })).then(
        (found) => current && setResult({ found, problem: null }),
        (error: unknown) =>
          current &&
          setResult({
            found: null,
            problem: error instanceof Error ? error.message : String(error),
          }),
      );
    }, PREVIEW_AFTER);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [plan]);
  return result;
}

function RulePreview({ plan }: { plan: RulePlan }) {
  const { found, problem } = useProposals(plan);
  const names = found?.slice(0, NAMES_SHOWN).map(({ name }) => name) ?? [];
  const rest = (found?.length ?? 0) - names.length;
  return (
    <div className="min-h-9.5 text-sm text-muted">
      {problem ??
        (found &&
          (found.length === 0
            ? 'It would change nothing in your list right now.'
            : `It would change ${plural(found.length, 'download')} in your list:`))}
      {names.length > 0 && (
        <p className="truncate">
          {names.join(', ')}
          {rest > 0 && ` and ${rest} more`}
        </p>
      )}
    </div>
  );
}

interface Keyed<T> {
  key: number;
  value: T;
}

let nextKey = 0;

function keyed<T>(values: readonly T[]): Keyed<T>[] {
  return values.map((value) => ({ key: nextKey++, value }));
}

function RuleForm({ draft, onDone }: { draft: Draft<RulePlan>; onDone: () => void }) {
  const nameId = useId();
  const [name, setName] = useState(draft.plan.name);
  const [all, setAll] = useState(draft.plan.all);
  const [conditions, setConditions] = useState(() => keyed(draft.plan.conditions));
  const [actions, setActions] = useState(() => keyed(draft.plan.actions));
  const [plan, setPlan] = useState(draft.plan);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    setPlan({
      name,
      enabled: draft.plan.enabled,
      all,
      conditions: conditions.map(({ value }) => value),
      actions: actions.map(({ value }) => value),
    });
    setProblem(null);
  }, [name, all, conditions, actions, draft.plan.enabled]);

  const unused = DOES.filter(({ value }) => !actions.some(({ value: { does } }) => does === value));
  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    try {
      await ask(commands.saveRule(draft.id, plan));
      onDone();
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
  };

  return (
    <form onSubmit={onSubmit} className="grid gap-5">
      <Field label="Name" id={nameId}>
        <input
          id={nameId}
          value={name}
          onChange={(event) => setName(event.target.value)}
          autoComplete="off"
          className={CONTROL}
        />
      </Field>
      <section aria-label="Conditions" className="grid gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="font-medium">If</h3>
          {conditions.length > 1 && (
            <Segmented
              label="How many conditions must fit"
              value={all ? 'all' : 'any'}
              options={[
                { value: 'all', label: 'All fit' },
                { value: 'any', label: 'One fits' },
              ]}
              onChange={(next) => setAll(next === 'all')}
            />
          )}
        </div>
        <ul className="grid gap-2">
          {conditions.map(({ key, value }) => (
            <ConditionLine
              key={key}
              condition={value}
              onChange={(next) =>
                setConditions(
                  conditions.map((line) => (line.key === key ? { key, value: next } : line)),
                )
              }
              onRemove={
                conditions.length > 1
                  ? () => setConditions(conditions.filter((line) => line.key !== key))
                  : null
              }
            />
          ))}
        </ul>
        <button
          type="button"
          onClick={() =>
            setConditions([...conditions, ...keyed([{ not: false, test: FRESH_TESTS.site }])])
          }
          className="pressable flex h-8 w-fit items-center gap-1.5 rounded-full px-3 text-muted hover:bg-high hover:text-text"
        >
          <Plus size={11} weight="bold" />
          Another condition
        </button>
      </section>
      <section aria-label="Actions" className="grid gap-2">
        <h3 className="font-medium">Then</h3>
        <ul className="grid gap-2">
          {actions.map(({ key, value }) => (
            <Line
              key={key}
              onRemove={
                actions.length > 1
                  ? () => setActions(actions.filter((line) => line.key !== key))
                  : null
              }
            >
              <div className="flex">
                <Picker
                  label="What to do"
                  value={value.does}
                  options={DOES.filter(
                    (option) => option.value === value.does || unused.includes(option),
                  )}
                  onChange={(does) =>
                    setActions(
                      actions.map((line) =>
                        line.key === key ? { key, value: freshAction(does) } : line,
                      ),
                    )
                  }
                />
              </div>
              <div className="px-1 pb-1">
                <ActionValue
                  key={value.does}
                  action={value}
                  onChange={(next) =>
                    setActions(
                      actions.map((line) => (line.key === key ? { key, value: next } : line)),
                    )
                  }
                />
              </div>
            </Line>
          ))}
        </ul>
        {unused[0] && (
          <button
            type="button"
            onClick={() =>
              unused[0] && setActions([...actions, ...keyed([freshAction(unused[0].value)])])
            }
            className="pressable flex h-8 w-fit items-center gap-1.5 rounded-full px-3 text-muted hover:bg-high hover:text-text"
          >
            <Plus size={11} weight="bold" />
            Another action
          </button>
        )}
      </section>
      {problem && (
        <p role="alert" className="text-fail">
          {problem}
        </p>
      )}
      <div className="flex items-end justify-between gap-4">
        <div className="min-w-0 flex-1">
          <RulePreview plan={plan} />
        </div>
        <Button type="submit" tone="main" disabled={!name.trim()}>
          Save
        </Button>
      </div>
    </form>
  );
}

export function RuleSheet({
  draft,
  onClose,
}: {
  draft: Draft<RulePlan> | null;
  onClose: () => void;
}) {
  const last = useRef(draft);
  if (draft) last.current = draft;
  const shown = last.current;
  if (!shown) return null;
  return (
    <Sheet
      wide
      title={shown.id === null ? 'New rule' : 'Edit rule'}
      open={draft !== null}
      onClose={onClose}
    >
      <RuleForm key={`${shown.id} ${draft !== null}`} draft={shown} onDone={onClose} />
    </Sheet>
  );
}
