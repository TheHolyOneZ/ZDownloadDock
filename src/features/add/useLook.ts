import { useCallback, useEffect, useState } from 'react';
import { ask, commands } from '@/lib/backend';
import type { Found, StreamMenu } from '@/lib/bindings';
import { firstChoice } from './FoundPicker';

const SETTLES = 300;

export type LookState =
  | { is: 'nothing' }
  | { is: 'looking' }
  | { is: 'found'; found: Found }
  | { is: 'stream'; stream: StreamMenu }
  | { is: 'needs_token'; site: string; hadOne: boolean }
  | { is: 'problem'; why: string };

const NOTHING: LookState = { is: 'nothing' };

export function useLook(text: string) {
  const [look, setLook] = useState<LookState>(NOTHING);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [round, setRound] = useState(0);
  const link = text.trim();

  useEffect(() => {
    let current = true;
    void round;
    const search = async () => {
      if (!link || /\s/.test(link) || !(await ask(commands.recognises(link)))) {
        if (current) setLook(NOTHING);
        return;
      }
      if (!current) return;
      setLook({ is: 'looking' });
      const answer = await ask(commands.lookInto(link));
      if (!current) return;
      if (answer.is === 'found') setChosen(firstChoice(answer.found));
      setLook(answer);
    };
    const timer = setTimeout(() => {
      search().catch((error: Error) => {
        if (current) setLook({ is: 'problem', why: error.message });
      });
    }, SETTLES);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [link, round]);

  const lookAgain = useCallback(() => setRound((before) => before + 1), []);
  return { look, chosen, setChosen, lookAgain };
}
