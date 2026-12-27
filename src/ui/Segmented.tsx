import { Radio } from '@base-ui/react/radio';
import { RadioGroup } from '@base-ui/react/radio-group';
import { motion } from 'motion/react';
import { useId } from 'react';

export interface Segment<T extends string> {
  value: T;
  label: string;
  note?: string;
}

interface SegmentedProps<T extends string> {
  label: string;
  value: T;
  options: readonly Segment<T>[];
  onChange: (value: T) => void;
}

export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
}: SegmentedProps<T>) {
  const marker = useId();
  return (
    <RadioGroup
      aria-label={label}
      value={value}
      onValueChange={(next) => onChange(next as T)}
      className="flex w-fit rounded-full bg-raised p-0.5"
    >
      {options.map((option) => (
        <Radio.Root
          key={option.value}
          value={option.value}
          className="pressable relative flex h-8 items-center rounded-full px-3.5 text-muted max-[800px]:px-2.5 hover:text-text data-checked:text-text"
        >
          {option.value === value && (
            <motion.span
              layoutId={marker}
              transition={{ type: 'spring', stiffness: 560, damping: 42 }}
              className="pointer-events-none absolute inset-0 rounded-full bg-high"
            />
          )}
          <span className="relative font-medium whitespace-nowrap">{option.label}</span>
          {option.note && (
            <span className="figure relative ml-1.5 text-xs text-faint max-[960px]:hidden">
              {option.note}
            </span>
          )}
        </Radio.Root>
      ))}
    </RadioGroup>
  );
}

interface ChoiceProps<T extends string> extends SegmentedProps<T> {
  hint?: string;
}

export function Choice<T extends string>({ hint, ...rest }: ChoiceProps<T>) {
  return (
    <div className="grid gap-2">
      <div>
        <div className="font-medium">{rest.label}</div>
        {hint && <p className="max-w-[52ch] text-muted">{hint}</p>}
      </div>
      <Segmented {...rest} />
    </div>
  );
}
