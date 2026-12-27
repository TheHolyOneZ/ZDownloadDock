const HOST = 'eu.zsync.zdownloaddock';

export interface Header {
  name: string;
  value: string;
}

export interface Wishes {
  folder?: string | null;
  category?: number | null;
  tags?: string[];
  paused?: boolean;
  headers?: Header[];
}

export interface Hello {
  name: string;
  version: string;
  window: boolean;
}

export interface Category {
  id: number;
  plan: { name: string };
}

export interface Added {
  downloads: { id: number; name: string }[];
  alreadyThere: number[];
  rejected: { text: string; reason: string }[];
}

interface Answer {
  value?: unknown;
  problem?: string;
  running?: boolean;
}

export class NotConnected extends Error {}
export class NotRunning extends Error {}

async function ask<T>(call: string, more: object = {}): Promise<T> {
  let answer: Answer;
  try {
    answer = await chrome.runtime.sendNativeMessage(HOST, { call, ...more });
  } catch (error) {
    throw new NotConnected(error instanceof Error ? error.message : String(error));
  }
  if (answer?.problem !== undefined) {
    throw answer.running === false ? new NotRunning(answer.problem) : new Error(answer.problem);
  }
  return answer?.value as T;
}

export const hello = () => ask<Hello>('hello');
export const show = () => ask('show');
export const categories = () => ask<Category[]>('categories');
export const add = (links: readonly string[], wishes: Wishes) =>
  ask<Added>('add', { links: links.join('\n'), wishes });
export const takeOver = (
  link: string,
  expected: { size: number | null; media: string | null },
  wishes: Wishes,
) => ask<{ id: number; waits: string | null }>('take_over', { link, expected, wishes, hold: true });
export const begin = (id: number) => ask('begin', { id });
