import { Copy } from '@phosphor-icons/react';
import { useState } from 'react';
import { copyText } from '@/lib/actions';
import { IconButton } from '@/ui/IconButton';
import { type Segment, Segmented } from '@/ui/Segmented';
import { Sheet } from '@/ui/Sheet';

type Way = 'shell' | 'python' | 'zdd';

const WINDOWS = navigator.userAgent.includes('Windows');
const HIDDEN = 'YOUR_TOKEN';

const WAYS: readonly Segment<Way>[] = [
  { value: 'shell', label: WINDOWS ? 'PowerShell' : 'curl' },
  { value: 'python', label: 'Python' },
  { value: 'zdd', label: 'zdd command' },
];

const REQUESTS: readonly [string, string][] = [
  ['GET /v1/status', 'Name and version of the app'],
  ['GET /v1/downloads', 'All downloads'],
  ['POST /v1/downloads', 'Adds links. Also takes folder, category, tags, paused and headers'],
  ['GET /v1/downloads/12', 'One download with its details'],
  ['POST /v1/downloads/12/pause', 'Pauses it'],
  ['POST /v1/downloads/12/resume', 'Resumes it'],
  ['DELETE /v1/downloads/12', 'Takes it off the list. With ?files=true the file goes too'],
  ['GET /v1/categories', 'All categories'],
  ['POST /v1/window', 'Brings the window to the front'],
  ['GET /v1/events', 'A WebSocket that sends every change'],
];

function examples(way: Way, port: number): { title: string; code: string }[] {
  const base = `http://127.0.0.1:${port}/v1`;
  const file = 'https://example.org/file.zip';
  if (way === 'zdd') {
    return [
      { title: 'Show the downloads', code: 'zdd list' },
      { title: 'Add one and wait until it is finished', code: `zdd add ${file} --wait` },
      { title: 'Follow every change', code: 'zdd watch' },
    ];
  }
  if (way === 'python') {
    const head = `import json, urllib.request\n\ndef ask(path, data=None):\n    body = json.dumps(data).encode() if data else None\n    headers = {"Authorization": "Bearer ${HIDDEN}"}\n    request = urllib.request.Request("${base}" + path, body, headers)\n    return json.load(urllib.request.urlopen(request))\n`;
    return [
      { title: 'Show the downloads', code: `${head}\nprint(ask("/downloads"))` },
      {
        title: 'Add one',
        code: `${head}\nask("/downloads", {"links": ["${file}"], "tags": ["work"]})`,
      },
    ];
  }
  if (WINDOWS) {
    const head = `-Headers @{ Authorization = "Bearer ${HIDDEN}" }`;
    return [
      { title: 'Show the downloads', code: `Invoke-RestMethod ${base}/downloads ${head}` },
      {
        title: 'Add one',
        code: `Invoke-RestMethod ${base}/downloads -Method Post ${head} -Body '{"links": ["${file}"]}'`,
      },
    ];
  }
  const head = `-H "Authorization: Bearer ${HIDDEN}"`;
  return [
    { title: 'Show the downloads', code: `curl ${base}/downloads \\\n  ${head}` },
    {
      title: 'Add one',
      code: `curl ${base}/downloads \\\n  ${head} \\\n  -d '{"links": ["${file}"]}'`,
    },
  ];
}

interface ApiGuideProps {
  open: boolean;
  onClose: () => void;
  port: number;
  token: string | null;
}

export function ApiGuide({ open, onClose, port, token }: ApiGuideProps) {
  const [way, setWay] = useState<Way>('shell');
  const filled = (code: string) => (token ? code.replaceAll(HIDDEN, token) : code);
  return (
    <Sheet wide title="Use the app from other programs" open={open} onClose={onClose}>
      <p className="text-muted">
        Programs on this computer talk to{' '}
        <span className="selectable">http://127.0.0.1:{port}</span> and send the token with every
        request.
        {token && ' When you copy an example, your token is filled in.'}
      </p>
      <div className="mt-4">
        <Segmented label="Kind of example" value={way} options={WAYS} onChange={setWay} />
      </div>
      <div className="mt-4 grid gap-4">
        {examples(way, port).map(({ title, code }) => (
          <div key={title} className="grid gap-1.5">
            <div className="flex items-center justify-between gap-3">
              <h3 className="font-medium">{title}</h3>
              <IconButton
                label={`Copy: ${title}`}
                icon={<Copy size={16} />}
                onClick={() => copyText(filled(code))}
              />
            </div>
            <pre className="selectable rounded-inner bg-raised px-4 py-3 font-mono text-xs leading-5 break-all whitespace-pre-wrap">
              {code}
            </pre>
          </div>
        ))}
      </div>
      {way === 'zdd' ? (
        <p className="mt-4 text-muted">
          zdd comes with the app and needs no token. It starts the app if it is closed.
          {!WINDOWS &&
            ' With the AppImage, write its name and then zdd, for example ./ZDownloadDock.AppImage zdd list.'}
        </p>
      ) : (
        <>
          <h3 className="mt-6 font-medium">All requests</h3>
          <dl className="mt-2">
            {REQUESTS.map(([request, meaning]) => (
              <div
                key={request}
                className="grid grid-cols-[minmax(0,15rem)_minmax(0,1fr)] gap-x-4 border-t border-line py-2 max-[640px]:grid-cols-1"
              >
                <dt className="selectable font-mono text-xs leading-5 break-all">{request}</dt>
                <dd className="text-muted">{meaning}</dd>
              </div>
            ))}
          </dl>
        </>
      )}
    </Sheet>
  );
}
