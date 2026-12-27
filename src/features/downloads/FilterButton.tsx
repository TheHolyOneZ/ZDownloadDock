import { Check, FunnelSimple, X } from '@phosphor-icons/react';
import { useMemo } from 'react';
import type { Download } from '@/lib/bindings';
import { count, host } from '@/lib/format';
import { KIND_NAMES, KINDS, kindOf } from '@/lib/kinds';
import { categoryName } from '@/lib/order';
import { type Filter, NO_CATEGORY, NO_FILTER, useDock } from '@/lib/store';
import { Popup } from '@/ui/Popup';

const MOST_SITES = 8;
const MOST_TAGS = 20;

interface Choice {
  value: string | number;
  label: string;
  amount: number;
}

function tally<T>(downloads: readonly Download[], read: (download: Download) => readonly T[]) {
  const found = new Map<T, number>();
  for (const download of downloads) {
    for (const value of read(download)) found.set(value, (found.get(value) ?? 0) + 1);
  }
  return found;
}

function mostUsed(found: ReadonlyMap<string, number>, most: number): Choice[] {
  return [...found]
    .sort(([a, m], [b, n]) => n - m || a.localeCompare(b))
    .slice(0, most)
    .map(([value, amount]) => ({ value, label: value, amount }));
}

function Group({
  title,
  choices,
  current,
  onChoose,
}: {
  title: string;
  choices: readonly Choice[];
  current: string | number | null;
  onChoose: (value: string | number | null) => void;
}) {
  if (choices.length === 0) return null;
  return (
    <fieldset className="mb-1.5 border-t border-line pt-1.5 first:border-0">
      <legend className="float-left w-full px-3 pt-1 pb-1 text-xs text-faint">{title}</legend>
      <div className="clear-both">
        {choices.map(({ value, label, amount }) => {
          const on = value === current;
          return (
            <button
              key={value}
              type="button"
              aria-pressed={on}
              onClick={() => onChoose(on ? null : value)}
              className={`pressable flex h-8 w-full items-center gap-2.5 rounded-[0.7rem] px-3 text-left hover:bg-high ${on ? 'font-semibold' : ''}`}
            >
              <span className="min-w-0 flex-1 truncate">{label}</span>
              {on ? (
                <Check size={13} weight="bold" />
              ) : (
                <span className="figure text-xs text-muted">{count(amount)}</span>
              )}
            </button>
          );
        })}
      </div>
    </fieldset>
  );
}

export function FilterButton({ downloads }: { downloads: readonly Download[] }) {
  const filter = useDock((state) => state.filter);
  const setFilter = useDock((state) => state.setFilter);
  const active = Object.values(filter).filter((value) => value !== null).length;
  return (
    <Popup
      className="w-64"
      trigger={
        <button
          type="button"
          aria-label="Filter"
          className={`pressable -my-1.5 -mr-1 flex h-8 shrink-0 items-center gap-2 rounded-full px-3 font-medium data-popup-open:bg-raised ${
            active > 0 ? 'bg-raised hover:bg-high' : 'hover:bg-raised'
          }`}
        >
          <FunnelSimple size={15} className={active > 0 ? '' : 'text-muted'} />
          Filter
          {active > 0 && <span className="figure text-muted">{active}</span>}
        </button>
      }
    >
      <Choices downloads={downloads} filter={filter} onChange={setFilter} />
    </Popup>
  );
}

function Choices({
  downloads,
  filter,
  onChange,
}: {
  downloads: readonly Download[];
  filter: Filter;
  onChange: (change: Partial<Filter>) => void;
}) {
  const categories = useDock((state) => state.order.categories);
  const kinds = useMemo(() => tally(downloads, (download) => [kindOf(download)]), [downloads]);
  const sorted = useMemo(
    () => tally(downloads, (download) => [download.category ?? NO_CATEGORY]),
    [downloads],
  );
  const tags = useMemo(() => tally(downloads, (download) => download.tags), [downloads]);
  const sites = useMemo(() => tally(downloads, (download) => [host(download.url)]), [downloads]);
  return (
    <>
      <Group
        title="Category"
        current={filter.category}
        choices={
          categories.length === 0
            ? []
            : [
                ...categories.map(({ id, plan }) => ({
                  value: id,
                  label: plan.name,
                  amount: sorted.get(id) ?? 0,
                })),
                {
                  value: NO_CATEGORY,
                  label: 'Without category',
                  amount: sorted.get(NO_CATEGORY) ?? 0,
                },
              ]
        }
        onChoose={(category) => onChange({ category: category as number | null })}
      />
      <Group
        title="Tag"
        current={filter.tag}
        choices={mostUsed(tags, MOST_TAGS)}
        onChoose={(tag) => onChange({ tag: tag as string | null })}
      />
      <Group
        title="File type"
        current={filter.kind}
        choices={KINDS.filter((kind) => kinds.has(kind) || kind === filter.kind).map((kind) => ({
          value: kind,
          label: KIND_NAMES[kind],
          amount: kinds.get(kind) ?? 0,
        }))}
        onChoose={(kind) => onChange({ kind: kind as Filter['kind'] })}
      />
      <Group
        title="From"
        current={filter.site}
        choices={mostUsed(sites, MOST_SITES)}
        onChoose={(site) => onChange({ site: site as string | null })}
      />
      {downloads.length === 0 && <p className="px-3 py-2 text-muted">Nothing to filter here.</p>}
    </>
  );
}

export function ActiveFilters() {
  const filter = useDock((state) => state.filter);
  const order = useDock((state) => state.order);
  const setFilter = useDock((state) => state.setFilter);
  const active: { key: keyof Filter; label: string }[] = [];
  if (filter.category !== null) {
    active.push({
      key: 'category',
      label:
        filter.category === NO_CATEGORY ? 'Without category' : categoryName(filter.category, order),
    });
  }
  if (filter.tag !== null) active.push({ key: 'tag', label: filter.tag });
  if (filter.kind !== null) active.push({ key: 'kind', label: KIND_NAMES[filter.kind] });
  if (filter.site !== null) active.push({ key: 'site', label: filter.site });
  return active.map(({ key, label }) => (
    <button
      key={key}
      type="button"
      aria-label={`Remove the filter ${label}`}
      onClick={() => setFilter({ [key]: NO_FILTER[key] })}
      className="pop-in pressable flex h-6.5 max-w-36 min-w-0 items-center gap-1.5 rounded-full bg-raised px-2.5 text-sm hover:bg-high"
    >
      <span className="truncate">{label}</span>
      <X size={10} weight="bold" className="shrink-0 text-muted" />
    </button>
  ));
}
