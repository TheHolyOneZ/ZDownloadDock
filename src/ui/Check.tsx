import { Checkbox } from '@base-ui/react/checkbox';
import { Check as Tick } from '@phosphor-icons/react';
import { useId } from 'react';

interface CheckProps {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

export function Check({ label, checked, onChange }: CheckProps) {
  const id = useId();
  return (
    <div className="flex items-center gap-2.5">
      <Checkbox.Root
        id={id}
        checked={checked}
        onCheckedChange={onChange}
        className="pressable grid size-5 shrink-0 place-items-center rounded-[0.4rem] bg-high data-checked:bg-ink data-checked:text-on-ink"
      >
        <Checkbox.Indicator>
          <Tick size={13} weight="bold" />
        </Checkbox.Indicator>
      </Checkbox.Root>
      <label htmlFor={id}>{label}</label>
    </div>
  );
}
