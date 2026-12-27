import { useEffect, useState } from 'react';
import { addLinks, addTorrentFiles, listenForNews, offerPlugin, undoLatest } from '@/lib/actions';
import { commands } from '@/lib/backend';
import { useDock } from '@/lib/store';
import { DotArrow } from '@/ui/DotArrow';
import { LOOKS_LIKE_LINKS } from './links';

function typing(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && target.closest('input, textarea') !== null;
}

async function take(links: string): Promise<void> {
  const { askFolder } = useDock.getState().settings ?? {};
  if (askFolder || (await commands.recognises(links).catch(() => false))) {
    useDock.getState().setAdding(links);
    return;
  }
  const { leftover } = await addLinks(links);
  if (leftover) useDock.getState().setAdding(leftover);
}

export function Catcher() {
  const [dragging, setDragging] = useState(false);

  useEffect(listenForNews, []);

  useEffect(() => {
    const onPaste = (event: ClipboardEvent) => {
      const pasted = event.clipboardData?.getData('text/plain') ?? '';
      if (typing(event.target) || !LOOKS_LIKE_LINKS.test(pasted)) return;
      event.preventDefault();
      void take(pasted);
    };
    const onDragOver = (event: DragEvent) => {
      if (!event.dataTransfer?.types.some((type) => type.startsWith('text/') || type === 'Files'))
        return;
      event.preventDefault();
      event.dataTransfer.dropEffect = 'copy';
      setDragging(true);
    };
    const onDragLeave = (event: DragEvent) => {
      if (event.relatedTarget === null) setDragging(false);
    };
    const onDrop = (event: DragEvent) => {
      setDragging(false);
      const data = event.dataTransfer;
      const torrents = [...(data?.files ?? [])].filter((file) => /\.torrent$/i.test(file.name));
      if (torrents.length > 0) {
        event.preventDefault();
        void addTorrentFiles(torrents);
        return;
      }
      const plugin = [...(data?.files ?? [])].find((file) => /\.wasm$/i.test(file.name));
      if (plugin) {
        event.preventDefault();
        void offerPlugin(plugin);
        return;
      }
      const dropped = data?.getData('text/uri-list') || data?.getData('text/plain') || '';
      if (!dropped) return;
      event.preventDefault();
      void take(
        dropped
          .split(/\r?\n/)
          .filter((line) => !line.startsWith('#'))
          .join('\n'),
      );
    };
    const onKey = (event: KeyboardEvent) => {
      const control = event.ctrlKey || event.metaKey;
      if (control && event.key.toLowerCase() === 'z' && !typing(event.target)) {
        event.preventDefault();
        undoLatest();
        return;
      }
      if (control && event.key.toLowerCase() === 'n') {
        event.preventDefault();
        useDock.getState().setAdding('');
      }
    };
    window.addEventListener('paste', onPaste);
    window.addEventListener('dragover', onDragOver);
    window.addEventListener('dragleave', onDragLeave);
    window.addEventListener('drop', onDrop);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('paste', onPaste);
      window.removeEventListener('dragover', onDragOver);
      window.removeEventListener('dragleave', onDragLeave);
      window.removeEventListener('drop', onDrop);
      window.removeEventListener('keydown', onKey);
    };
  }, []);

  return (
    <div
      aria-hidden={!dragging}
      className={`pointer-events-none fixed inset-0 z-60 rounded-(--corner) grid place-items-center bg-ground/92 transition-opacity duration-150 ${
        dragging ? 'opacity-100' : 'opacity-0'
      }`}
    >
      {dragging && (
        <div className="pop-in grid justify-items-center gap-6">
          <DotArrow size={16} />
          <p className="text-2xl font-medium">Drop to download</p>
        </div>
      )}
    </div>
  );
}
