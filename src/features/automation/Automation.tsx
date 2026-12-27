import { Plus } from '@phosphor-icons/react';
import { useState } from 'react';
import type { CategoryPlan, RulePlan } from '@/lib/bindings';
import { plural } from '@/lib/format';
import { EMPTY_CATEGORY, EMPTY_RULE } from '@/lib/order';
import { type AutomationPart, useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { type Segment, Segmented } from '@/ui/Segmented';
import { Categories } from './Categories';
import { CategorySheet } from './CategorySheet';
import { History } from './History';
import { RuleSheet } from './RuleSheet';
import { Rules } from './Rules';

export interface Draft<T> {
  id: number | null;
  plan: T;
}

const PARTS: readonly Segment<AutomationPart>[] = [
  { value: 'categories', label: 'Categories' },
  { value: 'rules', label: 'Rules' },
  { value: 'history', label: 'History' },
];

export function AutomationHeadline() {
  const { categories, rules } = useDock((state) => state.order);
  const active = rules.filter((rule) => rule.plan.enabled).length;
  return (
    <span className="truncate">
      {categories.length === 0 && rules.length === 0
        ? 'Files can sort themselves'
        : `${plural(categories.length, 'category').replace('categorys', 'categories')}, ${plural(active, 'active rule')}`}
    </span>
  );
}

export function Automation() {
  const part = useDock((state) => state.automationPart);
  const setPart = useDock((state) => state.openAutomation);
  const [category, setCategory] = useState<Draft<CategoryPlan> | null>(null);
  const [rule, setRule] = useState<Draft<RulePlan> | null>(null);
  return (
    <div className="scroll-area flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto pr-4 pb-4 pl-1.5">
      <div className="flex shrink-0 items-center justify-between gap-3">
        <Segmented label="Automation" value={part} options={PARTS} onChange={setPart} />
        {part === 'categories' && (
          <Button onClick={() => setCategory({ id: null, plan: EMPTY_CATEGORY })}>
            <Plus size={13} weight="bold" />
            New category
          </Button>
        )}
        {part === 'rules' && (
          <Button onClick={() => setRule({ id: null, plan: EMPTY_RULE })}>
            <Plus size={13} weight="bold" />
            New rule
          </Button>
        )}
      </div>
      {part === 'categories' && <Categories onEdit={setCategory} />}
      {part === 'rules' && <Rules onEdit={setRule} />}
      {part === 'history' && <History />}
      <CategorySheet draft={category} onClose={() => setCategory(null)} />
      <RuleSheet draft={rule} onClose={() => setRule(null)} />
    </div>
  );
}
