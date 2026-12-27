import { Clock } from '@phosphor-icons/react';
import { useMemo } from 'react';
import { startNow, startsLater } from '@/lib/actions';
import type { Outside, Schedule as Rules } from '@/lib/bindings';
import { readClock, readMegabytes, showClock, showMegabytes } from '@/lib/entry';
import { moment } from '@/lib/format';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { Entry } from '@/ui/Entry';
import { Choice } from '@/ui/Segmented';
import { Toggle } from '@/ui/Toggle';
import { useSettings } from '../settings/useSettings';
import { Week } from './Week';

const OUTSIDE: readonly { value: Outside; label: string }[] = [
  { value: 'pause', label: 'Wait' },
  { value: 'slow', label: 'Slow down' },
];

function RulesCard({ rules, change }: { rules: Rules; change: (part: Partial<Rules>) => void }) {
  return (
    <Card title="Rules" order={2}>
      <div className="grid gap-5">
        <Toggle
          label="Use the schedule"
          hint="Full speed only in the chosen hours."
          checked={rules.enabled}
          onChange={(enabled) => change({ enabled })}
        />
        <div className="flex gap-4">
          <Entry
            label="From"
            value={rules.from}
            show={showClock}
            read={readClock}
            onSave={(from) => change({ from })}
            mistake="Write a time like 23:30."
          />
          <Entry
            label="Until"
            value={rules.to}
            show={showClock}
            read={readClock}
            onSave={(to) => change({ to })}
            mistake="Write a time like 07:00."
          />
        </div>
        <Choice
          label="In all other hours"
          value={rules.outside}
          options={OUTSIDE}
          onChange={(outside) => change({ outside })}
        />
        {rules.outside === 'slow' && (
          <Entry
            label="Slow speed"
            value={rules.slowLimit as number | null}
            show={showMegabytes}
            read={(text) => readMegabytes(text) ?? undefined}
            onSave={(slowLimit) => slowLimit !== null && change({ slowLimit })}
            mistake="Write a number like 0.5."
            unit="MB/s"
          />
        )}
        {rules.enabled && rules.days.length === 0 && (
          <p role="status" className="text-fail">
            No day is chosen, so nothing downloads at full speed.
          </p>
        )}
      </div>
    </Card>
  );
}

function Later() {
  const downloads = useDock((state) => state.downloads);
  const later = useMemo(
    () => downloads.filter(startsLater).toSorted((a, b) => (a.startAt ?? 0) - (b.startAt ?? 0)),
    [downloads],
  );
  return (
    <Card title="Starting later" order={3} className="col-span-full">
      {later.length === 0 ? (
        <p className="text-muted">
          No download has its own start time. You can set one in the details of a download.
        </p>
      ) : (
        <ul>
          {later.map((download) => (
            <li
              key={download.id}
              className="flex h-11 items-center gap-3 border-t border-line first:border-0"
            >
              <Clock size={16} className="shrink-0 text-muted" />
              <span className="min-w-0 flex-1 truncate font-semibold">{download.name}</span>
              <span className="figure text-muted">
                {download.startAt !== null && moment(download.startAt)}
              </span>
              <Button className="h-7.5!" onClick={() => startNow(download)}>
                Start now
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

export function Schedule() {
  const { settings, change, problem } = useSettings();
  if (!settings) return null;
  const update = (part: Partial<Rules>) => change({ schedule: { ...settings.schedule, ...part } });
  return (
    <div className="scroll-area min-h-0 flex-1 overflow-y-auto pr-4 pb-4 pl-1.5">
      {problem && (
        <p role="alert" className="mb-3 text-fail">
          {problem}
        </p>
      )}
      <div className="grid grid-cols-[minmax(0,1fr)_19rem] gap-3.5 max-[1000px]:grid-cols-1">
        <Week schedule={settings.schedule} change={update} />
        <RulesCard rules={settings.schedule} change={update} />
        <Later />
      </div>
    </div>
  );
}
