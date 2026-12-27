import { X } from '@phosphor-icons/react';
import { type KeyboardEvent, useState } from 'react';

interface WordsFieldProps {
  id?: string;
  label: string;
  words: readonly string[];
  onChange: (words: string[]) => void;
  placeholder?: string;
  separators?: RegExp;
  suggestions?: readonly string[];
}

const SPACE_OR_COMMA = /[\s,;]+/;

export function WordsField({
  id,
  label,
  words,
  onChange,
  placeholder,
  separators = SPACE_OR_COMMA,
  suggestions = [],
}: WordsFieldProps) {
  const [draft, setDraft] = useState('');
  const add = (text: string) => {
    const fresh = text
      .split(separators)
      .map((word) => word.trim())
      .filter((word) => word && !words.includes(word));
    if (fresh.length > 0) onChange([...new Set([...words, ...fresh])]);
    setDraft('');
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'Enter' && draft.trim()) {
      event.preventDefault();
      add(draft);
    } else if (event.key === 'Backspace' && draft === '' && words.length > 0) {
      onChange(words.slice(0, -1));
    }
  };
  const open = suggestions.filter((word) => !words.includes(word)).slice(0, 8);
  return (
    <div className="grid min-w-0 gap-2">
      <div className="field flex min-h-9 flex-wrap items-center gap-1.5 px-1.5 py-1 focus-within:border-(--shade-3)">
        {words.map((word) => (
          <span
            key={word}
            className="pop-in flex h-6.5 max-w-full items-center gap-1 rounded-full bg-high pr-1 pl-2.5"
          >
            <span className="truncate" title={word}>
              {word}
            </span>
            <button
              type="button"
              aria-label={`Remove ${word}`}
              onClick={() => onChange(words.filter((other) => other !== word))}
              className="pressable grid size-4.5 shrink-0 place-items-center rounded-full text-muted hover:bg-line hover:text-text"
            >
              <X size={10} weight="bold" />
            </button>
          </span>
        ))}
        <input
          id={id}
          aria-label={label}
          value={draft}
          onChange={(event) => {
            const { value } = event.target;
            if (separators.test(value) && value.trim()) add(value);
            else setDraft(value);
          }}
          onKeyDown={onKeyDown}
          onBlur={() => draft.trim() && add(draft)}
          placeholder={words.length === 0 ? placeholder : undefined}
          autoComplete="off"
          spellCheck={false}
          className="h-6.5 min-w-14 flex-1 bg-transparent px-2 outline-none placeholder:text-faint"
        />
      </div>
      {open.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {open.map((word) => (
            <button
              key={word}
              type="button"
              onClick={() => add(word)}
              className="pressable h-6.5 max-w-full truncate rounded-full border border-high px-2.5 text-muted hover:bg-high hover:text-text"
            >
              {word}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
