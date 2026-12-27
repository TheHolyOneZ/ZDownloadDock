import { Select } from '@base-ui/react/select';
import { CaretDown, Check } from '@phosphor-icons/react';

export interface PickerOption<T extends string> {
  value: T;
  label: string;
  note?: string;
}

interface PickerProps<T extends string> {
  label: string;
  value: T;
  options: readonly PickerOption<T>[];
  onChange: (value: T) => void;
}

export function Picker<T extends string>({ label, value, options, onChange }: PickerProps<T>) {
  return (
    <Select.Root value={value} onValueChange={(next) => next !== null && onChange(next as T)}>
      <Select.Trigger
        aria-label={label}
        className="pressable flex h-8 shrink-0 items-center gap-2 rounded-full px-3 font-medium hover:bg-raised data-popup-open:bg-raised"
      >
        {options.find((option) => option.value === value)?.label}
        <CaretDown size={12} className="text-muted" />
      </Select.Trigger>
      <Select.Portal>
        <Select.Positioner
          side="bottom"
          align="end"
          sideOffset={6}
          alignItemWithTrigger={false}
          className="z-50 outline-none"
        >
          <Select.Popup className="sheet min-w-44 rounded-[1.1rem] p-1.5 outline-none">
            {options.map((option) => (
              <Select.Item
                key={option.value}
                value={option.value}
                className="flex h-8 items-center gap-3 rounded-[0.7rem] px-3 outline-none data-highlighted:bg-high"
              >
                <Select.ItemText className="flex-1">{option.label}</Select.ItemText>
                {option.note && <span className="figure text-xs text-muted">{option.note}</span>}
                <Check
                  size={13}
                  weight="bold"
                  className={option.value === value ? '' : 'invisible'}
                />
              </Select.Item>
            ))}
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  );
}
