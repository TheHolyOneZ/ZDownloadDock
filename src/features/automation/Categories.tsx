import { PencilSimple, Plus, Trash } from '@phosphor-icons/react';
import { useState } from 'react';
import { attempt } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Category, CategoryPlan } from '@/lib/bindings';
import { plural } from '@/lib/format';
import { countIn, describeCategory, TEMPLATES, templatePlan } from '@/lib/order';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { CategoryIcon } from '@/ui/CategoryIcon';
import { IconButton } from '@/ui/IconButton';
import { Sheet } from '@/ui/Sheet';
import type { Draft } from './Automation';
import { Sortable } from './Sortable';

async function addTemplates(templates: typeof TEMPLATES): Promise<void> {
  for (const template of templates) await ask(commands.saveCategory(null, templatePlan(template)));
}

function Start() {
  return (
    <div className="rise grid flex-1 place-content-center justify-items-center gap-1.5 p-8 text-center">
      <h3 className="text-xl font-medium">No categories yet</h3>
      <p className="max-w-[54ch] text-muted">
        A category can catch files by their ending or website and give them a folder of their own.
        Start with one of these, or make your own.
      </p>
      <div className="mt-4 flex max-w-xl flex-wrap justify-center gap-2">
        {TEMPLATES.map((template) => (
          <Button key={template.name} onClick={() => attempt(addTemplates([template]))}>
            <CategoryIcon name={template.icon} size={15} />
            {template.name}
          </Button>
        ))}
      </div>
      <button
        type="button"
        onClick={() => attempt(addTemplates(TEMPLATES))}
        className="pressable mt-3 rounded-full px-3 py-1 font-medium underline decoration-shade-4 underline-offset-3 hover:decoration-text"
      >
        Add all six
      </button>
    </div>
  );
}

export function Categories({ onEdit }: { onEdit: (draft: Draft<CategoryPlan>) => void }) {
  const categories = useDock((state) => state.order.categories);
  const downloads = useDock((state) => state.downloads);
  const setFilter = useDock((state) => state.setFilter);
  const setView = useDock((state) => state.setView);
  const [removing, setRemoving] = useState<Category | null>(null);
  const missing = TEMPLATES.filter(
    ({ name }) => !categories.some(({ plan }) => plan.name.toLowerCase() === name.toLowerCase()),
  );

  if (categories.length === 0) {
    return (
      <Card label="Categories" order={1} className="flex flex-1 flex-col">
        <Start />
      </Card>
    );
  }
  const show = (category: Category) => {
    setView('all');
    setFilter({ category: category.id });
  };
  return (
    <>
      <Card table label="Categories" order={1} className="shrink-0 pt-2!">
        <Sortable
          label="Categories"
          ids={categories.map(({ id }) => id)}
          onOrder={(ids) => attempt(ask(commands.orderCategories(ids)))}
        >
          {(id) => {
            const category = categories.find((known) => known.id === id);
            if (!category) return null;
            const { plan } = category;
            const amount = countIn(id, downloads);
            return (
              <>
                <span className="grid size-10 shrink-0 place-items-center rounded-full bg-raised">
                  <CategoryIcon name={plan.icon} size={19} />
                </span>
                <div className="min-w-0 flex-1">
                  <h3 className="truncate font-semibold">{plan.name}</h3>
                  <p className="truncate text-muted" title={plan.endings.join(' ')}>
                    {describeCategory(plan)}
                  </p>
                </div>
                <span
                  className="w-1/4 truncate text-muted @max-[46rem]:hidden"
                  title={plan.folder ?? undefined}
                >
                  {plan.folder ?? 'Usual folder'}
                </span>
                <button
                  type="button"
                  disabled={amount === 0}
                  onClick={() => show(category)}
                  className="pressable figure w-28 shrink-0 rounded-full px-2 py-1 text-right text-muted enabled:hover:bg-raised enabled:hover:text-text"
                >
                  {amount === 0 ? 'Empty' : plural(amount, 'download')}
                </button>
                <span className="flex shrink-0">
                  <IconButton
                    label={`Edit ${plan.name}`}
                    icon={<PencilSimple size={16} />}
                    onClick={() => onEdit(category)}
                  />
                  <IconButton
                    label={`Delete ${plan.name}`}
                    icon={<Trash size={16} />}
                    onClick={() => setRemoving(category)}
                  />
                </span>
              </>
            );
          }}
        </Sortable>
      </Card>
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-3 text-muted">
        <span className="mr-auto">The first category that fits a file gets it.</span>
        {missing.map((template) => (
          <button
            key={template.name}
            type="button"
            onClick={() => attempt(addTemplates([template]))}
            className="pressable flex h-7 items-center gap-1.5 rounded-full border border-high px-2.5 hover:bg-raised hover:text-text"
          >
            <Plus size={10} weight="bold" />
            {template.name}
          </button>
        ))}
      </div>
      <Sheet
        title={`Delete ${removing?.plan.name ?? 'the category'}?`}
        open={removing !== null}
        onClose={() => setRemoving(null)}
      >
        <p className="text-muted">
          Its downloads stay in the list and its files stay where they are. They only lose the
          category.
        </p>
        <div className="mt-5 flex justify-end gap-2">
          <Button onClick={() => setRemoving(null)}>Keep it</Button>
          <Button
            tone="main"
            onClick={() => {
              if (removing) attempt(ask(commands.removeCategory(removing.id)));
              setRemoving(null);
            }}
          >
            Delete
          </Button>
        </div>
      </Sheet>
    </>
  );
}
