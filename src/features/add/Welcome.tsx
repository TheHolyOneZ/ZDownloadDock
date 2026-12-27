import { Plus } from '@phosphor-icons/react';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { DotArrow } from '@/ui/DotArrow';

export function Welcome() {
  const setAdding = useDock((state) => state.setAdding);
  const folder = useDock((state) => state.settings?.downloadDirectory ?? state.folder);
  return (
    <Card label="Start" className="grid min-h-0 flex-1 place-items-center">
      <div className="grid justify-items-center text-center">
        <DotArrow size={18} />
        <h2 className="mt-9 text-2xl font-medium">Drop a link to start</h2>
        <p className="mt-2 max-w-[44ch] text-base text-muted">
          Drag one in from your browser, press Ctrl+V anywhere, or paste a whole list at once.
        </p>
        <Button tone="main" className="mt-6 h-10 px-5" onClick={() => setAdding('')}>
          <Plus size={15} weight="bold" />
          Add links
        </Button>
        <p className="mt-5 max-w-[60ch] text-faint break-all">Files go to {folder}</p>
      </div>
    </Card>
  );
}
