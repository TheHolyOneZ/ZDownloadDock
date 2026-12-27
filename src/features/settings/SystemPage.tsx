import { PuzzlePiece } from '@phosphor-icons/react';
import { useEffect, useState } from 'react';
import { attempt, copyText } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Browser, SystemSettings } from '@/lib/bindings';
import { readWhole } from '@/lib/entry';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { Entry } from '@/ui/Entry';
import { Toggle } from '@/ui/Toggle';
import { ApiGuide } from './ApiGuide';
import { ExtensionGuide } from './ExtensionGuide';
import type { SettingsPageProps } from './useSettings';
import { Webhooks } from './Webhooks';

function Browsers() {
  const [browsers, setBrowsers] = useState<Browser[] | null>(null);
  const [guided, setGuided] = useState<Browser | null>(null);
  useEffect(() => {
    attempt(ask(commands.browsers()).then(setBrowsers));
  }, []);
  return (
    <Card title="Browsers" order={1} className="col-span-full">
      <p className="max-w-[72ch] text-muted">
        With the ZDownloadDock extension a browser hands its downloads to this app. Turn a browser
        on and follow the guide to add the extension. If the app cannot get a file, the browser
        keeps it.
      </p>
      {browsers?.length === 0 && <p className="mt-4">No supported browser was found.</p>}
      {browsers && browsers.length > 0 && (
        <ul className="mt-4 grid grid-cols-2 gap-2.5 max-[900px]:grid-cols-1">
          {browsers.map((browser) => {
            const { name, connected } = browser;
            return (
              <li
                key={name}
                className="flex min-h-14 items-center gap-3 rounded-inner bg-raised py-2 pr-4 pl-3"
              >
                <span
                  className={`grid size-9 shrink-0 place-items-center rounded-full transition-colors duration-300 ${
                    connected ? 'bg-ink text-on-ink' : 'bg-high text-muted'
                  }`}
                >
                  <PuzzlePiece size={17} />
                </span>
                <div className="min-w-0 flex-1">
                  <Toggle
                    label={name}
                    checked={connected}
                    onChange={(on) =>
                      attempt(
                        ask(commands.connectBrowser(name, on)).then((all) => {
                          setBrowsers(all);
                          if (on) setGuided(browser);
                        }),
                      )
                    }
                  />
                </div>
                {connected && <Button onClick={() => setGuided(browser)}>Guide</Button>}
              </li>
            );
          })}
        </ul>
      )}
      <ExtensionGuide browser={guided} onClose={() => setGuided(null)} />
    </Card>
  );
}

function Autostart() {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    attempt(ask(commands.startsWithSystem()).then(setOn));
  }, []);
  return (
    <Toggle
      label="Start with the computer"
      hint="It starts without its window."
      checked={on ?? false}
      onChange={(wanted) => attempt(ask(commands.startWithSystem(wanted)).then(setOn))}
    />
  );
}

function LocalApi({ settings, change }: SettingsPageProps) {
  const { api } = settings;
  const [token, setToken] = useState<string | null>(null);
  const [guide, setGuide] = useState(false);
  const load = (renew: boolean) => attempt(ask(commands.apiToken(renew)).then(setToken));
  const copy = () => token && copyText(token);
  return (
    <Card title="Other programs" order={4} className="col-span-full">
      <div className="grid gap-5">
        <Toggle
          label="Local API"
          hint="Lets scripts and programs on this computer control ZDownloadDock, if they know the token. Nothing outside this computer can reach it."
          checked={api.enabled}
          onChange={(enabled) => change({ api: { ...api, enabled } })}
        />
        {api.enabled && (
          <div className="flex flex-wrap items-start gap-x-10 gap-y-5">
            <Entry
              label="Port"
              value={api.port}
              show={String}
              read={readPort}
              onSave={(port) => change({ api: { ...api, port } })}
              mistake="Write a number from 1024 to 65535."
            />
            <div className="grid min-w-0 flex-1 gap-1.5">
              <span className="font-medium">Token</span>
              <div className="flex flex-wrap items-center gap-2">
                {token ? (
                  <>
                    <code className="selectable figure rounded-[1.125rem] bg-raised px-4 py-2 break-all">
                      {token}
                    </code>
                    <Button onClick={copy}>Copy</Button>
                    <Button onClick={() => load(true)}>Make a new one</Button>
                  </>
                ) : (
                  <Button onClick={() => load(false)}>Show the token</Button>
                )}
              </div>
              <p className="max-w-[60ch] text-sm text-muted">
                Whoever has it can add and remove downloads. A new one makes the old one useless.
              </p>
            </div>
            <Button
              onClick={() => {
                load(false);
                setGuide(true);
              }}
              className="self-end"
            >
              How to use it
            </Button>
            <ApiGuide open={guide} onClose={() => setGuide(false)} port={api.port} token={token} />
          </div>
        )}
      </div>
    </Card>
  );
}

const readPort = readWhole(1024, 65535);

export function SystemPage({ settings, change }: SettingsPageProps) {
  const { system } = settings;
  const update = (part: Partial<SystemSettings>) => change({ system: { ...system, ...part } });
  return (
    <>
      <Browsers />
      <Card title="In the background" order={2}>
        <div className="grid gap-5">
          <Toggle
            label="Icon in the tray"
            checked={system.tray}
            onChange={(tray) => update({ tray, keepRunning: tray && system.keepRunning })}
          />
          <Toggle
            label="Keep running when the window is closed"
            hint="Downloads go on in the background. Quit with the icon in the tray."
            checked={system.keepRunning}
            onChange={(keepRunning) => update({ keepRunning, tray: system.tray || keepRunning })}
          />
          <Autostart />
          <Toggle
            label="Keep the computer awake during downloads"
            checked={system.keepAwake}
            onChange={(keepAwake) => update({ keepAwake })}
          />
        </div>
      </Card>
      <Card title="Notifications" order={3}>
        <div className="grid gap-5">
          <Toggle
            label="When something is finished"
            hint="Only while the window is not in front."
            checked={system.notifyFinished}
            onChange={(notifyFinished) => update({ notifyFinished })}
          />
          <Toggle
            label="When something needs you"
            hint="Failed downloads, missing logins and locked archives."
            checked={system.notifyProblems}
            onChange={(notifyProblems) => update({ notifyProblems })}
          />
        </div>
      </Card>
      <LocalApi settings={settings} change={change} />
      <Webhooks hooks={settings.webhooks} />
    </>
  );
}
