import type { Download } from '@/lib/bindings';
import { useDock } from '@/lib/store';

export function Marks({ download }: { download: Download }) {
  const category = useDock((state) =>
    download.category === null
      ? undefined
      : state.order.categories.find(({ id }) => id === download.category)?.plan.name,
  );
  const [first, ...others] = download.tags;
  if (!category && !first) return null;
  return (
    <span className="flex shrink-0 items-center gap-1 text-xs text-muted @max-[46rem]:hidden">
      {category && (
        <span
          className="max-w-20 truncate rounded-full bg-high px-2 leading-4.5 group-aria-selected:bg-(--shade-5) group-aria-selected:text-text"
          title={category}
        >
          {category}
        </span>
      )}
      {first && (
        <span
          className="max-w-16 truncate rounded-full border border-high px-1.5 group-aria-selected:border-(--shade-4) group-aria-selected:text-text leading-4 @max-[58rem]:hidden"
          title={first}
        >
          {first}
        </span>
      )}
      {others.length > 0 && (
        <span className="@max-[58rem]:hidden" title={others.join(', ')}>
          +{others.length}
        </span>
      )}
    </span>
  );
}
