import { AllButton } from '@/features/downloads/AllButton';
import { useHistory } from '@/lib/history';
import type { Period } from '@/lib/statistics';
import { type Segment, Segmented } from '@/ui/Segmented';
import { Bars } from './Bars';
import { Figures } from './Figures';
import { Hours } from './Hours';
import { Kinds } from './Kinds';
import { Latest } from './Latest';

const PERIODS: readonly Segment<Period>[] = [
  { value: 'week', label: 'Week' },
  { value: 'month', label: 'Month' },
  { value: 'year', label: 'Year' },
];

export function Overview() {
  const files = useHistory((state) => state.files);
  const problem = useHistory((state) => state.problem);
  const period = useHistory((state) => state.period);
  const setPeriod = useHistory((state) => state.setPeriod);

  return (
    <div className="scroll-area flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto pr-4 pb-4 pl-1.5">
      <div className="flex shrink-0 items-center justify-between gap-3">
        <Segmented label="Period" value={period} options={PERIODS} onChange={setPeriod} />
        <AllButton />
      </div>
      {problem && (
        <p role="alert" className="text-fail">
          The statistics could not be read. {problem}
        </p>
      )}
      <Figures files={files} period={period} />
      <div className="grid shrink-0 grid-cols-[minmax(0,1fr)_minmax(0,2fr)_minmax(0,1fr)] gap-3.5 max-[1080px]:grid-cols-2 max-[1080px]:[&>:nth-child(2)]:order-last max-[1080px]:[&>:nth-child(2)]:col-span-2">
        <Kinds files={files} period={period} />
        <Bars files={files} period={period} />
        <Hours files={files} period={period} />
      </div>
      <Latest />
    </div>
  );
}
