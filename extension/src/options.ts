export interface Options {
  take: boolean;
  smallest: number;
  only: string[];
  never: string[];
  sites: string[];
  login: boolean;
}

export const USUAL: Options = {
  take: true,
  smallest: 0,
  only: [],
  never: [],
  sites: [],
  login: false,
};

export const LOGIN_NEEDS: chrome.permissions.Permissions = {
  permissions: ['cookies'],
  origins: ['<all_urls>'],
};

export async function read(): Promise<Options> {
  const saved = await chrome.storage.local.get('options');
  return { ...USUAL, ...(saved.options as Partial<Options> | undefined) };
}

export async function change(part: Partial<Options>): Promise<Options> {
  const next = { ...(await read()), ...part };
  await chrome.storage.local.set({ options: next });
  return next;
}

export interface Handed {
  name: string;
  taken: boolean;
  note: string;
}

const KEPT = 4;

export async function recent(): Promise<Handed[]> {
  const saved = await chrome.storage.local.get('recent');
  return Array.isArray(saved.recent) ? (saved.recent as Handed[]) : [];
}

export async function remember(one: Handed): Promise<void> {
  const others = (await recent()).filter(({ name }) => name !== one.name);
  await chrome.storage.local.set({ recent: [one, ...others].slice(0, KEPT) });
}

export function siteOf(url: string | undefined): string | null {
  if (!url) return null;
  try {
    const { protocol, hostname } = new URL(url);
    return /^https?:$/.test(protocol) ? hostname.replace(/^www\./, '') : null;
  } catch {
    return null;
  }
}

export function onSite(url: string | undefined, sites: readonly string[]): boolean {
  const site = siteOf(url);
  return site !== null && sites.some((known) => site === known || site.endsWith(`.${known}`));
}

export function endingsIn(text: string): string[] {
  const words = text.toLowerCase().split(/[\s,;]+/);
  return [...new Set(words.map((word) => word.replace(/^[*.]+/, '')).filter(Boolean))];
}

export function hasEnding(name: string, endings: readonly string[]): boolean {
  const lower = name.toLowerCase();
  return endings.some((ending) => lower.endsWith(`.${ending}`));
}

export interface Item {
  url: string;
  name: string;
  size: number | null;
  page: string | undefined;
  incognito: boolean;
  byExtension: boolean;
}

export function wanted(item: Item, options: Options): boolean {
  if (!options.take || item.incognito || item.byExtension) return false;
  if (!/^https?:/i.test(item.url)) return false;
  if (onSite(item.url, options.sites) || onSite(item.page, options.sites)) return false;
  if (item.size !== null && item.size < options.smallest) return false;
  if (hasEnding(item.name, options.never)) return false;
  return options.only.length === 0 || hasEnding(item.name, options.only);
}
