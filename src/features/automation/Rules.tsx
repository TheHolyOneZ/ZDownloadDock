import { Switch } from '@base-ui/react/switch';
import { PencilSimple, Play, Trash } from '@phosphor-icons/react';
import { useState } from 'react';
import { attempt, offerUndo } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Rule, RulePlan, WhichRules } from '@/lib/bindings';
import { describeRule, EMPTY_RULE } from '@/lib/order';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { IconButton } from '@/ui/IconButton';
import type { Draft } from './Automation';
import { RunSheet } from './RunSheet';
import { Sortable } from './Sortable';

const EXAMPLES: readonly { label: string; plan: RulePlan }[] = [
  {
    label: 'Archives: own folder, extract, delete',
    plan: {
      name: 'Archives',
      enabled: true,
      all: true,
      conditions: [{ not: false, test: { about: 'ending', endings: ['zip', 'rar', '7z'] } }],
      actions: [
        { does: 'folder', path: 'Archives' },
        { does: 'extract', extract: true },
        { does: 'remove_archive', remove: true },
      ],
    },
  },
  {
    label: 'Large files: ask before starting',
    plan: {
      name: 'Large files',
      enabled: true,
      all: true,
      conditions: [{ not: false, test: { about: 'size', atLeast: 10_000_000_000, atMost: null } }],
      actions: [{ does: 'pause' }],
    },
  },
  {
    label: 'One website: folder and speed limit',
    plan: {
      name: 'A website',
      enabled: true,
      all: true,
      conditions: [{ not: false, test: { about: 'site', sites: [] } }],
      actions: [
        { does: 'folder', path: '{site}' },
        { does: 'speed_limit', limit: 5_000_000 },
      ],
    },
  },
];

function removeRule(rule: Rule, order: readonly Rule[]): void {
  attempt(
    ask(commands.removeRule(rule.id)).then(() =>
      offerUndo(`Deleted ${rule.plan.name}`, () =>
        attempt(
          ask(commands.saveRule(null, rule.plan)).then(({ rules }) => {
            const back = rules.at(-1)?.id;
            if (back === undefined) return undefined;
            const ids = order.map(({ id }) => (id === rule.id ? back : id));
            return ask(commands.orderRules(ids));
          }),
        ),
      ),
    ),
  );
}

export function Rules({ onEdit }: { onEdit: (draft: Draft<RulePlan>) => void }) {
  const order = useDock((state) => state.order);
  const { rules } = order;
  const [running, setRunning] = useState<{ which: WhichRules; name: string } | null>(null);

  if (rules.length === 0) {
    return (
      <Card label="Rules" order={1} className="flex flex-1 flex-col">
        <div className="rise grid flex-1 place-content-center justify-items-center gap-1.5 p-8 text-center">
          <h3 className="text-xl font-medium">No rules yet</h3>
          <p className="max-w-[56ch] text-muted">
            A rule says what to do with certain downloads: another folder, a tag, a speed limit,
            extracting. What you choose yourself always wins, and everything can be undone.
          </p>
          <div className="mt-4 grid gap-2">
            {EXAMPLES.map(({ label, plan }) => (
              <Button key={label} onClick={() => onEdit({ id: null, plan })}>
                {label}
              </Button>
            ))}
            <Button tone="main" onClick={() => onEdit({ id: null, plan: EMPTY_RULE })}>
              Start from nothing
            </Button>
          </div>
        </div>
      </Card>
    );
  }
  return (
    <>
      <Card table label="Rules" order={1} className="shrink-0 pt-2!">
        <Sortable
          label="Rules"
          ids={rules.map(({ id }) => id)}
          onOrder={(ids) => attempt(ask(commands.orderRules(ids)))}
        >
          {(id) => {
            const rule = rules.find((known) => known.id === id);
            if (!rule) return null;
            const { plan } = rule;
            const words = describeRule(plan, order);
            return (
              <>
                <Switch.Root
                  aria-label={`Use ${plan.name}`}
                  checked={plan.enabled}
                  onCheckedChange={(enabled) =>
                    attempt(ask(commands.saveRule(id, { ...plan, enabled })))
                  }
                  className="h-6 w-10 shrink-0 rounded-full bg-high p-0.5 transition-colors duration-150 data-checked:bg-ink"
                >
                  <Switch.Thumb className="block size-5 rounded-full bg-shade-2 transition-transform duration-200 ease-(--ease-snap) data-checked:translate-x-4 data-checked:bg-on-ink" />
                </Switch.Root>
                <div
                  className={`min-w-0 flex-1 transition-opacity duration-200 ${plan.enabled ? '' : 'opacity-55'}`}
                >
                  <h3 className="truncate font-semibold">{plan.name}</h3>
                  <p className="text-muted [overflow-wrap:anywhere]">
                    {words.when}, <span className="text-text">{words.what}</span>.
                  </p>
                </div>
                <span className="flex shrink-0">
                  <IconButton
                    label="Use it on the list"
                    icon={<Play size={15} weight="fill" />}
                    onClick={() => setRunning({ which: { which: 'one', id }, name: plan.name })}
                  />
                  <IconButton
                    label={`Edit ${plan.name}`}
                    icon={<PencilSimple size={16} />}
                    onClick={() => onEdit(rule)}
                  />
                  <IconButton
                    label={`Delete ${plan.name}`}
                    icon={<Trash size={16} />}
                    onClick={() => removeRule(rule, rules)}
                  />
                </span>
              </>
            );
          }}
        </Sortable>
      </Card>
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 px-3 text-muted">
        <span>If two rules want different things, the upper one wins.</span>
        <Button onClick={() => setRunning({ which: { which: 'all' }, name: 'Sort the list' })}>
          Sort the whole list
        </Button>
      </div>
      <RunSheet run={running} onClose={() => setRunning(null)} />
    </>
  );
}
