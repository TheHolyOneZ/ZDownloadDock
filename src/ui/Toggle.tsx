import { Switch } from '@base-ui/react/switch';
import { useId } from 'react';

interface ToggleProps {
  label: string;
  hint?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}

export function Toggle({ label, hint, checked, onChange }: ToggleProps) {
  const id = useId();
  return (
    <div className="flex items-center justify-between gap-6">
      <div className="min-w-0 wrap-anywhere">
        <label htmlFor={id} className="font-medium">
          {label}
        </label>
        {hint && <p className="max-w-[46ch] text-sm text-muted">{hint}</p>}
      </div>
      <Switch.Root
        id={id}
        checked={checked}
        onCheckedChange={onChange}
        className="group h-6 w-10 shrink-0 rounded-full bg-high p-0.5 transition-colors duration-150 data-checked:bg-ink"
      >
        <Switch.Thumb className="block size-5 rounded-full bg-shade-2 transition-transform duration-200 ease-(--ease-snap) data-checked:translate-x-4 data-checked:bg-on-ink" />
      </Switch.Root>
    </div>
  );
}
