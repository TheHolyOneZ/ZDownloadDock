interface PillsProps<T extends string> {
  label: string;
  options: readonly { value: T; label: string }[];
  chosen: readonly T[];
  onChange: (chosen: T[]) => void;
}

export function Pills<T extends string>({ label, options, chosen, onChange }: PillsProps<T>) {
  return (
    <fieldset aria-label={label} className="flex min-w-0 flex-wrap gap-1.5">
      {options.map((option) => {
        const on = chosen.includes(option.value);
        return (
          <button
            key={option.value}
            type="button"
            aria-pressed={on}
            onClick={() =>
              onChange(
                on ? chosen.filter((value) => value !== option.value) : [...chosen, option.value],
              )
            }
            className={`pressable h-8 rounded-full px-3 font-medium ${
              on ? 'bg-ink text-on-ink' : 'bg-raised text-muted hover:bg-high hover:text-text'
            }`}
          >
            {option.label}
          </button>
        );
      })}
    </fieldset>
  );
}
