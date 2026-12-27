import { Archive, ArrowClockwise, Hourglass, Key, Stop, Warning, X } from '@phosphor-icons/react';
import { actOnExtraction } from '@/lib/actions';
import type { Extraction } from '@/lib/bindings';
import {
  adviseExtraction,
  explainExtraction,
  isLocked,
  needsYou,
  partComes,
} from '@/lib/extractions';
import { bytes, percent, plural } from '@/lib/format';
import { useDock } from '@/lib/store';
import { Bar } from '@/ui/Bar';
import { Button } from '@/ui/Button';
import { IconButton } from '@/ui/IconButton';

function Explanation({ extraction }: { extraction: Extraction }) {
  const comes = useDock((state) => partComes(extraction, state.downloads));
  const { state, problem, progress } = extraction;
  if (state === 'running') {
    return (
      <p className="truncate text-muted" title={progress?.file}>
        {progress?.file || 'Opening the archive'}
      </p>
    );
  }
  if (state === 'waiting') {
    return (
      <p className="text-muted [overflow-wrap:anywhere]">
        {comes
          ? `Waiting for ${problem?.detail}`
          : `${problem?.detail ?? 'A part'} is missing. Put it into the same folder, then try again.`}
      </p>
    );
  }
  if (state === 'failed') {
    return (
      <p className="[overflow-wrap:anywhere]">
        <span className="text-fail">{explainExtraction(extraction)}.</span>{' '}
        <span className="text-muted">{adviseExtraction(extraction)}</span>
      </p>
    );
  }
  return (
    <p className="text-muted">{state === 'queued' ? 'Waiting for its turn' : 'Stopped by you'}</p>
  );
}

function Act({ extraction }: { extraction: Extraction }) {
  const setUnlocking = useDock((state) => state.setUnlocking);
  const comes = useDock((state) => partComes(extraction, state.downloads));
  const { state, problem } = extraction;
  if (state === 'running' || state === 'queued' || (state === 'waiting' && comes)) return null;
  if (isLocked(extraction)) {
    return (
      <Button tone="main" onClick={() => setUnlocking(extraction.id)}>
        Enter password
      </Button>
    );
  }
  if (problem?.kind === 'suspicious') {
    return (
      <Button onClick={() => actOnExtraction(extraction, 'start_anyway')}>Extract anyway</Button>
    );
  }
  if (problem?.kind === 'dangerous') return null;
  return (
    <Button onClick={() => actOnExtraction(extraction, 'start')}>
      <ArrowClockwise size={14} />
      {state === 'stopped' ? 'Extract' : 'Try again'}
    </Button>
  );
}

export function OpenArchive({ extraction }: { extraction: Extraction }) {
  const needy = useDock((state) => needsYou(extraction, state.downloads));
  const { state, progress } = extraction;
  const running = state === 'running';
  const Sign = isLocked(extraction)
    ? Key
    : state === 'failed'
      ? Warning
      : state === 'waiting' || state === 'queued'
        ? Hourglass
        : Archive;
  const parts = extraction.parts > 1 ? `${plural(extraction.parts, 'part')}, ` : '';
  return (
    <li className="rise row-line relative flex min-h-16 items-center gap-3.5 px-3 py-3">
      <span
        className={`grid size-10 shrink-0 place-items-center rounded-full transition-colors duration-300 ${
          running ? 'bg-ink text-on-ink' : needy ? 'bg-raised text-fail' : 'bg-raised text-muted'
        }`}
      >
        <Sign size={19} />
      </span>
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline gap-2.5">
          <h3 className="truncate font-semibold" title={extraction.path}>
            {extraction.name}
          </h3>
          <span className="figure shrink-0 text-faint">
            {parts}
            {bytes(extraction.packedBytes)}
          </span>
        </div>
        <Explanation extraction={extraction} />
        {running && (
          <div className="mt-2">
            <Bar share={progress?.total ? progress.done / progress.total : null} moving />
          </div>
        )}
      </div>
      {running && (
        <span className="value w-14 shrink-0 text-right text-xl">
          {progress && percent(progress.done, progress.total)}
        </span>
      )}
      <div className="flex shrink-0 items-center gap-1">
        <Act extraction={extraction} />
        {running ? (
          <IconButton
            label="Stop"
            icon={<Stop size={15} weight="fill" />}
            onClick={() => actOnExtraction(extraction, 'stop')}
          />
        ) : (
          <IconButton
            label="Remove from list"
            icon={<X size={15} />}
            onClick={() => actOnExtraction(extraction, 'remove')}
          />
        )}
      </div>
    </li>
  );
}
