import { useId, useState } from 'react';
import { ask, commands } from '@/lib/backend';
import type { Details, Download, Options } from '@/lib/bindings';
import {
  nextTime,
  readClock,
  readHeaders,
  readMegabytes,
  readRatio,
  readWhole,
  showClock,
  showHeaders,
  showMegabytes,
  showRatio,
} from '@/lib/entry';
import { isArchive } from '@/lib/kinds';
import { nameOfKey, networkName } from '@/lib/networks';
import { useDock } from '@/lib/store';
import { CONTROL, Entry, Field } from '@/ui/Entry';
import { Picker } from '@/ui/Picker';
import { Toggle } from '@/ui/Toggle';

interface DetailsFormProps {
  download: Download;
  details: Details;
  onSaved: (details: Details) => void;
}

const readConnections = readWhole(1, 32);
const ANY = '';

type Unpack = 'usual' | 'yes' | 'no';

function minutesOf(milliseconds: number | null): number | null {
  if (milliseconds === null || milliseconds <= Date.now()) return null;
  const date = new Date(milliseconds);
  return date.getHours() * 60 + date.getMinutes();
}

export function DetailsForm({ download, details, onSaved }: DetailsFormProps) {
  const [problem, setProblem] = useState<{ field: string; text: string } | null>(null);
  const problemOf = (field: string) => (problem?.field === field ? problem.text : null);
  const [headers, setHeaders] = useState<string | null>(null);
  const headersId = useId();
  const { options } = details;
  const torrent = download.kind === 'torrent';
  const { networks } = useDock((state) => state.networks);
  const choices = [
    { value: ANY, label: 'Any network' },
    ...networks
      .filter((network) => network.state === 'ready' || network.key === options.network)
      .map((network) => ({ value: network.key, label: networkName(network, networks) })),
  ];
  const hasRelay = useDock((state) => Boolean(state.settings?.relay.site));
  const relayed = download.kind === 'http' && hasRelay;
  const automatic = useDock((state) => state.settings?.archives.automatic ?? false);
  const unpack: Unpack = options.extract === null ? 'usual' : options.extract ? 'yes' : 'no';
  const missing =
    options.network !== null &&
    !networks.some((network) => network.key === options.network && network.state === 'ready');

  const save = async (field: string, change: Partial<Options>, startAt = download.startAt) => {
    try {
      onSaved(await ask(commands.setOptions(download.id, { ...options, ...change }, startAt)));
      setProblem(null);
      return true;
    } catch (error) {
      setProblem({ field, text: error instanceof Error ? error.message : String(error) });
      return false;
    }
  };

  const saveHeaders = async () => {
    if (headers === null) return;
    if (await save('headers', { headers: readHeaders(headers) })) setHeaders(null);
  };

  return (
    <div className="grid gap-4 border-t border-line pt-5">
      <Entry
        label="Start at"
        hint="Leave this empty to start as soon as possible."
        value={minutesOf(download.startAt)}
        show={(minutes) => (minutes === null ? '' : showClock(minutes))}
        read={(text) => (text.trim() === '' ? null : readClock(text))}
        onSave={(minutes) => void save('start', {}, minutes === null ? null : nextTime(minutes))}
        mistake="Write a time like 23:30."
        placeholder="Now"
        problem={problemOf('start')}
      />
      <Entry
        label="Speed limit"
        value={options.speedLimit}
        show={showMegabytes}
        read={readMegabytes}
        onSave={(speedLimit) => void save('limit', { speedLimit })}
        problem={problemOf('limit')}
        mistake="Write a number like 2.5, or leave it empty."
        placeholder="None"
        unit="MB/s"
      />
      {(torrent || isArchive(download.name) || options.extract !== null) && (
        <div className="grid justify-items-start gap-1.5">
          <div className="font-medium">Extract when finished</div>
          <div className="rounded-full bg-raised">
            <Picker<Unpack>
              label="Extract when finished"
              value={unpack}
              options={[
                { value: 'usual', label: automatic ? 'Yes, as in Settings' : 'No, as in Settings' },
                { value: 'yes', label: 'Yes' },
                { value: 'no', label: 'No' },
              ]}
              onChange={(next) =>
                void save('extract', { extract: next === 'usual' ? null : next === 'yes' })
              }
            />
          </div>
        </div>
      )}
      {torrent && (
        <>
          <Entry
            label="Upload limit"
            value={options.uploadLimit}
            show={showMegabytes}
            read={readMegabytes}
            onSave={(uploadLimit) => void save('upload', { uploadLimit })}
            problem={problemOf('upload')}
            mistake="Write a number like 2.5, or leave it empty."
            placeholder="None"
            unit="MB/s"
          />
          <Entry
            label="Seed until ratio"
            hint="1 means you gave back as much as you got."
            value={options.ratioPercent}
            show={showRatio}
            read={readRatio}
            onSave={(ratioPercent) => void save('ratio', { ratioPercent })}
            problem={problemOf('ratio')}
            mistake="Write a number like 1.5, or leave it empty."
            placeholder="Default"
          />
          <Toggle
            label="Download in order"
            hint="Useful for watching a video early. It can be slower."
            checked={options.inOrder ?? false}
            onChange={(inOrder) => void save('order', { inOrder })}
          />
        </>
      )}
      {!torrent && (
        <>
          <Entry
            label="Connections"
            value={options.connections}
            show={(value) => (value === null ? '' : String(value))}
            read={(text) => (text.trim() === '' ? null : readConnections(text))}
            onSave={(connections) => void save('connections', { connections })}
            problem={problemOf('connections')}
            mistake="Write a number from 1 to 32."
            placeholder="Default"
          />
          {(choices.length > 2 || options.network !== null) && (
            <div className="grid justify-items-start gap-1.5">
              <div className="font-medium">Network</div>
              <div className="rounded-full bg-raised">
                <Picker
                  label="Network for this download"
                  value={options.network ?? ANY}
                  options={
                    missing && !choices.some((choice) => choice.value === options.network)
                      ? [
                          ...choices,
                          {
                            value: options.network ?? ANY,
                            label: nameOfKey(options.network ?? ANY, networks),
                          },
                        ]
                      : choices
                  }
                  onChange={(network) => void save('network', { network: network || null })}
                />
              </div>
              {missing && (
                <p role="status" className="text-sm text-muted">
                  It waits until this network is connected.
                </p>
              )}
            </div>
          )}
          {relayed && (
            <div className="grid justify-items-start gap-1.5">
              <div className="font-medium">Through the relay</div>
              <div className="rounded-full bg-raised">
                <Picker<Unpack>
                  label="Through the relay"
                  value={options.relay === null ? 'usual' : options.relay ? 'yes' : 'no'}
                  options={[
                    { value: 'usual', label: 'As in Settings' },
                    { value: 'yes', label: 'Yes' },
                    { value: 'no', label: 'No' },
                  ]}
                  onChange={(next) =>
                    void save('relay', { relay: next === 'usual' ? null : next === 'yes' })
                  }
                />
              </div>
            </div>
          )}
          <Entry
            label="Checksum"
            hint="The finished file is only accepted if it matches."
            value={options.checksum}
            show={(value) => value ?? ''}
            read={(text) => text.trim() || null}
            onSave={(checksum) => void save('checksum', { checksum })}
            problem={problemOf('checksum')}
            mistake=""
            placeholder="MD5, SHA-1, SHA-256 or SHA-512"
            className="w-full"
          />
          <Field
            label="Extra headers"
            hint="One per line, for example Referer: https://example.org"
            id={headersId}
            problem={problemOf('headers')}
          >
            <textarea
              id={headersId}
              rows={3}
              value={headers ?? showHeaders(options.headers)}
              onChange={(event) => setHeaders(event.target.value)}
              onBlur={() => void saveHeaders()}
              aria-describedby={`${headersId}-note`}
              spellCheck={false}
              className={`${CONTROL} h-auto w-full resize-none py-2 whitespace-pre`}
            />
          </Field>
        </>
      )}
    </div>
  );
}
