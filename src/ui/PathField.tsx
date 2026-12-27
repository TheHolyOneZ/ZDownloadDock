import { FolderOpen } from '@phosphor-icons/react';
import { useRef } from 'react';
import { commands } from '@/lib/backend';
import { CONTROL } from './Entry';
import { IconButton } from './IconButton';

interface TextWithWordsProps {
  id?: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  words: readonly string[];
  placeholder?: string;
  folder?: boolean;
}

export function TextWithWords({
  id,
  label,
  value,
  onChange,
  words,
  placeholder,
  folder = false,
}: TextWithWordsProps) {
  const field = useRef<HTMLInputElement>(null);
  const insert = (word: string) => {
    const at = field.current?.selectionStart ?? value.length;
    onChange(`${value.slice(0, at)}{${word}}${value.slice(field.current?.selectionEnd ?? at)}`);
    requestAnimationFrame(() => {
      field.current?.focus();
      field.current?.setSelectionRange(at + word.length + 2, at + word.length + 2);
    });
  };
  const choose = async () => {
    const chosen = await commands.chooseFolder();
    if (chosen) onChange(chosen);
  };
  return (
    <div className="grid min-w-0 gap-1.5">
      <div className="flex gap-1.5">
        <input
          ref={field}
          id={id}
          aria-label={label}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          className={`${CONTROL} flex-1`}
        />
        {folder && (
          <IconButton
            label="Choose a folder"
            icon={<FolderOpen size={17} />}
            onClick={() => void choose()}
            className="size-9! bg-raised"
          />
        )}
      </div>
      <div className="flex flex-wrap items-center gap-1 text-xs text-faint">
        Fill in
        {words.map((word) => (
          <button
            key={word}
            type="button"
            onClick={() => insert(word)}
            className="pressable rounded-full border border-high px-2 leading-5 text-muted hover:bg-high hover:text-text"
          >
            {word}
          </button>
        ))}
      </div>
    </div>
  );
}
