import { type KeyboardEvent, type ReactNode, useId, useState } from 'react';

export const CONTROL = 'field h-9 min-w-0 px-3.5';

interface FieldProps {
  label: string;
  hint?: ReactNode;
  problem?: string | null;
  id: string;
  children: ReactNode;
}

export function Field({ label, hint, problem, id, children }: FieldProps) {
  return (
    <div className="grid content-start gap-1.5">
      <label htmlFor={id} className="font-medium">
        {label}
      </label>
      {children}
      {problem ? (
        <p id={`${id}-note`} role="alert" className="max-w-[52ch] text-sm text-fail">
          {problem}
        </p>
      ) : (
        hint && (
          <p id={`${id}-note`} className="max-w-[52ch] text-sm text-muted">
            {hint}
          </p>
        )
      )}
    </div>
  );
}

interface EntryProps<T> {
  label: string;
  hint?: ReactNode;
  value: T;
  show: (value: T) => string;
  read: (text: string) => T | undefined;
  onSave: (value: T) => void;
  mistake: string;
  problem?: string | null;
  unit?: string;
  placeholder?: string;
  className?: string;
}

export function Entry<T>({
  label,
  hint,
  value,
  show,
  read,
  onSave,
  mistake,
  problem = null,
  unit,
  placeholder,
  className = 'w-24',
}: EntryProps<T>) {
  const id = useId();
  const [draft, setDraft] = useState<string | null>(null);
  const wrong = draft !== null && read(draft) === undefined;

  const save = () => {
    if (draft === null) return;
    const next = read(draft);
    if (next === undefined) return;
    setDraft(null);
    if (show(next) !== show(value)) onSave(next);
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Enter') save();
    if (event.key === 'Escape' && draft !== null) {
      event.stopPropagation();
      setDraft(null);
    }
  };

  return (
    <Field label={label} hint={hint} problem={wrong ? mistake : problem} id={id}>
      <div className="flex items-center gap-2">
        <input
          id={id}
          value={draft ?? show(value)}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={save}
          onKeyDown={onKeyDown}
          placeholder={placeholder}
          aria-invalid={wrong || problem !== null}
          aria-describedby={wrong || problem || hint ? `${id}-note` : undefined}
          spellCheck={false}
          autoComplete="off"
          className={`${CONTROL} ${className}`}
        />
        {unit && <span className="text-muted">{unit}</span>}
      </div>
    </Field>
  );
}
