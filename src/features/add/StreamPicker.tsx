import { Radio } from '@base-ui/react/radio';
import { RadioGroup } from '@base-ui/react/radio-group';
import { FilmSlate, SpeakerHigh } from '@phosphor-icons/react';
import { useId } from 'react';
import type { StreamMenu, StreamQuality, Wishes } from '@/lib/bindings';
import { bytes, duration } from '@/lib/format';
import { Picker } from '@/ui/Picker';

function titleOf({ height, fps, bandwidth }: StreamQuality): string {
  if (height) return `${height}p${fps && fps > 31 ? ` ${Math.round(fps)}` : ''}`;
  return bandwidth ? 'Sound only' : 'As it is';
}

function rateOf({ bandwidth }: StreamQuality): string {
  return bandwidth ? `${(bandwidth / 1_000_000).toFixed(1)} Mbit/s` : '';
}

interface StreamPickerProps {
  menu: StreamMenu;
  name: string | null;
  wish: Wishes['stream'] | null;
  onChange: (change: Partial<Wishes>) => void;
}

export function StreamPicker({ menu, name, wish, onChange }: StreamPickerProps) {
  const id = useId();
  const { qualities, sounds, seconds } = menu;
  const sized = qualities.some((one) => one.bytes !== null);
  const quality = wish?.quality ?? qualities[0]?.id ?? '';
  const sound = wish?.sound ?? (sounds.find((one) => one.usual) ?? sounds[0])?.id ?? '';
  const choose = (change: { quality?: string; sound?: string }) =>
    onChange({ stream: { quality: quality || null, sound: sound || null, ...change } });

  return (
    <section aria-label="Video stream" className="grid min-w-0 gap-3">
      <div className="flex items-center gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-full bg-raised">
          <FilmSlate size={20} />
        </span>
        <div className="min-w-0 flex-1">
          <label htmlFor={id} className="sr-only">
            Name of the video
          </label>
          <input
            id={id}
            value={name ?? menu.name}
            onChange={(event) => onChange({ name: event.target.value })}
            placeholder={menu.name}
            spellCheck={false}
            className="field h-10 w-full px-3.5 font-medium"
          />
        </div>
        {seconds !== null && (
          <span className="figure shrink-0 text-muted">{duration(seconds)}</span>
        )}
      </div>
      {qualities.length > 1 && (
        <RadioGroup
          aria-label="Quality"
          value={quality}
          onValueChange={(next) => choose({ quality: next as string })}
          className="scroll-area grid max-h-[min(16rem,34vh)] overflow-y-auto rounded-inner bg-raised p-1.5"
        >
          {qualities.map((one) => (
            <Radio.Root
              key={one.id}
              value={one.id}
              className="group flex h-9 items-center gap-3 rounded-[0.7rem] px-2.5 text-left outline-none hover:bg-high focus-visible:bg-high"
            >
              <span className="grid size-[1.125rem] shrink-0 place-items-center rounded-full border border-faint group-data-checked:border-ink group-data-checked:bg-ink">
                <Radio.Indicator className="size-1.5 rounded-full bg-on-ink" />
              </span>
              <span className="figure min-w-0 flex-1 truncate font-medium">{titleOf(one)}</span>
              <span className="figure shrink-0 text-muted">{rateOf(one)}</span>
              {sized && (
                <span className="figure w-20 shrink-0 text-right text-muted">
                  {one.bytes === null ? '' : `~ ${bytes(one.bytes)}`}
                </span>
              )}
            </Radio.Root>
          ))}
        </RadioGroup>
      )}
      {sounds.length > 1 && (
        <div className="flex w-fit max-w-full items-center rounded-full bg-raised pl-3">
          <SpeakerHigh size={15} className="shrink-0 text-muted" />
          <Picker
            label="Sound"
            value={sound}
            options={sounds.map((one) => ({ value: one.id, label: one.name }))}
            onChange={(next) => choose({ sound: next })}
          />
        </div>
      )}
    </section>
  );
}
