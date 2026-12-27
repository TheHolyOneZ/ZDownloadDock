import { useState } from 'react';
import { attempt, notices } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Appearance } from '@/lib/bindings';
import { plural } from '@/lib/format';
import { clearHistory, useHistory } from '@/lib/history';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { Choice } from '@/ui/Segmented';
import { Toggle } from '@/ui/Toggle';
import type { SettingsPageProps } from './useSettings';

const APPEARANCES: readonly { value: Appearance; label: string }[] = [
  { value: 'dark', label: 'Dark' },
  { value: 'light', label: 'Light' },
  { value: 'system', label: 'Like the system' },
];

function Statistics() {
  const amount = useHistory((state) => state.files.length);
  const [asking, setAsking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const clear = () => {
    setAsking(false);
    clearHistory().then(
      () => setProblem(null),
      (error: unknown) => setProblem(error instanceof Error ? error.message : String(error)),
    );
  };
  return (
    <Card title="Statistics" order={2}>
      <p className="text-muted">
        The charts remember size, type and time of {plural(amount, 'finished file')}, but no names
        and no links. This stays on your computer.
      </p>
      <div className="mt-4 flex gap-2">
        {asking ? (
          <>
            <Button tone="main" onClick={clear}>
              Yes, clear them
            </Button>
            <Button onClick={() => setAsking(false)}>Keep them</Button>
          </>
        ) : (
          <Button onClick={() => setAsking(true)} disabled={amount === 0}>
            Clear the statistics
          </Button>
        )}
      </div>
      {problem && (
        <p role="alert" className="mt-3 text-fail">
          {problem}
        </p>
      )}
    </Card>
  );
}

async function told(work: Promise<boolean>, title: string): Promise<void> {
  if (await ask(work)) notices.add({ title });
}

export function LookPage({ settings, change }: SettingsPageProps) {
  return (
    <>
      <Card title="Appearance" order={1}>
        <div className="grid gap-5">
          <Choice
            label="Colours"
            value={settings.appearance}
            options={APPEARANCES}
            onChange={(appearance) => change({ appearance })}
          />
          <Toggle
            label="Less motion"
            hint="Turns off the animations."
            checked={settings.reduceMotion}
            onChange={(reduceMotion) => change({ reduceMotion })}
          />
        </div>
      </Card>
      <Statistics />
      <Card title="Settings file and logs" order={3} className="col-span-full">
        <p className="max-w-[72ch] text-muted">
          The file holds your settings, categories and rules. Passwords, logins and your downloads
          are not in it. The logs help when something goes wrong.
        </p>
        <div className="mt-4 flex flex-wrap gap-2">
          <Button onClick={() => attempt(told(commands.exportSettings(), 'Settings saved'))}>
            Save to a file
          </Button>
          <Button onClick={() => attempt(told(commands.importSettings(), 'Settings loaded'))}>
            Load from a file
          </Button>
          <Button onClick={() => attempt(ask(commands.showLogs()))}>Open the logs</Button>
        </div>
      </Card>
    </>
  );
}
