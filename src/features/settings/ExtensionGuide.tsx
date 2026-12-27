import { CheckCircle, CircleNotch } from '@phosphor-icons/react';
import { type ReactNode, useEffect, useState } from 'react';
import { attempt, copyText } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Browser } from '@/lib/bindings';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Sheet } from '@/ui/Sheet';

const PAGES = { chromium: 'chrome://extensions', firefox: 'about:debugging#/runtime/this-firefox' };

function Step({
  number,
  title,
  children,
}: {
  number: number;
  title: string;
  children?: ReactNode;
}) {
  return (
    <li className="grid grid-cols-[1.75rem_minmax(0,1fr)] gap-x-3">
      <span className="figure grid size-7 place-items-center rounded-full bg-raised font-semibold">
        {number}
      </span>
      <div className="min-w-0 pt-1">
        <p className="font-medium">{title}</p>
        {children}
      </div>
    </li>
  );
}

function Copyable({ text, more }: { text: string; more?: ReactNode }) {
  return (
    <div className="mt-2 flex flex-wrap items-center gap-2">
      <p className="selectable min-w-52 flex-1 rounded-[1.125rem] bg-raised px-4 py-2 break-all">
        {text}
      </p>
      <Button onClick={() => copyText(text)}>Copy</Button>
      {more}
    </div>
  );
}

function Steps({ browser, folder }: { browser: Browser; folder: string }) {
  const { name, firefox } = browser;
  return (
    <ol className="grid gap-5">
      <Step number={1} title="The extension is ready in this folder">
        <Copyable
          text={folder}
          more={<Button onClick={() => attempt(ask(commands.showExtension(firefox)))}>Open</Button>}
        />
      </Step>
      <Step number={2} title={`Open this address in ${name}`}>
        <Copyable text={firefox ? PAGES.firefox : PAGES.chromium} />
      </Step>
      {firefox ? (
        <Step number={3} title="Click “Load Temporary Add-on”">
          <p className="mt-1 text-muted">Then choose the file manifest.json in the folder above.</p>
        </Step>
      ) : (
        <>
          <Step number={3} title="Turn on “Developer mode”">
            <p className="mt-1 text-muted">The switch is at the top right of that page.</p>
          </Step>
          <Step number={4} title="Click “Load unpacked”">
            <p className="mt-1 text-muted">
              Then choose the folder above. Leave it where it is, the browser reads it from there.
            </p>
          </Step>
        </>
      )}
    </ol>
  );
}

export function ExtensionGuide({
  browser,
  onClose,
}: {
  browser: Browser | null;
  onClose: () => void;
}) {
  const [shown, setShown] = useState(browser);
  const [folder, setFolder] = useState<string | null>(null);
  const [opened, setOpened] = useState(0);
  const [problem, setProblem] = useState<string | null>(null);
  const seen = useDock((state) => state.browserSeen);
  const connected = seen !== null && seen >= opened;

  useEffect(() => {
    if (!browser) return;
    setShown(browser);
    setOpened(Date.now());
    setFolder(null);
    setProblem(null);
    ask(commands.prepareExtension(browser.firefox)).then(setFolder, (error: Error) =>
      setProblem(error.message),
    );
  }, [browser]);

  return (
    <Sheet
      wide
      title={shown ? `Add the extension to ${shown.name}` : ''}
      open={browser !== null}
      onClose={onClose}
    >
      {problem && (
        <p role="alert" className="text-fail">
          {problem}
        </p>
      )}
      {shown && folder && (
        <>
          <Steps browser={shown} folder={folder} />
          {shown.firefox && (
            <p className="mt-5 text-muted">
              Firefox forgets an extension added this way when it closes. It only keeps extensions
              that Mozilla has signed.
            </p>
          )}
          <div
            role="status"
            className={`mt-6 flex items-center gap-3 rounded-inner px-4 py-3 transition-colors duration-300 ${
              connected ? 'bg-ink text-on-ink' : 'bg-raised text-muted'
            }`}
          >
            {connected ? (
              <CheckCircle size={20} weight="fill" className="shrink-0" />
            ) : (
              <CircleNotch size={20} className="shrink-0 animate-spin" />
            )}
            <span className="min-w-0">
              {connected
                ? 'The extension is connected. Downloads in this browser now come here.'
                : 'Waiting for the extension. If you already added it, click its icon once.'}
            </span>
          </div>
        </>
      )}
    </Sheet>
  );
}
