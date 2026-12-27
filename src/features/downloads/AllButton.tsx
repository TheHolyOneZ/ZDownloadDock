import { Pause, Play } from '@phosphor-icons/react';
import { useMemo } from 'react';
import { canPause, pause, resume } from '@/lib/actions';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';

export function AllButton() {
  const downloads = useDock((state) => state.downloads);
  const pausable = useMemo(
    () => downloads.filter((download) => canPause(download) && download.status !== 'seeding'),
    [downloads],
  );
  const paused = useMemo(
    () => downloads.filter((download) => download.status === 'paused'),
    [downloads],
  );
  if (pausable.length > 0) {
    return (
      <Button aria-label="Pause all" onClick={() => pause(pausable)}>
        <Pause size={14} weight="fill" />
        <span className="max-[960px]:hidden">Pause all</span>
      </Button>
    );
  }
  if (paused.length > 0) {
    return (
      <Button aria-label="Resume all" onClick={() => resume(paused)}>
        <Play size={14} weight="fill" />
        <span className="max-[960px]:hidden">Resume all</span>
      </Button>
    );
  }
  return null;
}
