import { create } from 'zustand';
import { ask, commands, events } from './backend';
import type {
  Activity,
  AppEvent,
  Download,
  Extraction,
  Gate,
  NetworkReport,
  Order,
  PluginOffer,
  Settings,
} from './bindings';
import { gather, type Unpacking } from './extractions';
import { host } from './format';
import { loadHistory } from './history';
import { type FileKind, kindOf } from './kinds';
import { celebrate } from './moments';
import { recordTraffic } from './traffic';

export type Page =
  'overview' | 'downloads' | 'archives' | 'automation' | 'schedule' | 'networks' | 'settings';
export type AutomationPart = 'categories' | 'rules' | 'history';
export type SettingsPart =
  'downloads' | 'archives' | 'torrents' | 'network' | 'system' | 'plugins' | 'look' | 'about';
export type View = 'all' | 'active' | 'queued' | 'paused' | 'done' | 'failed' | 'favorites';

export const NO_CATEGORY = 0;

export interface Filter {
  kind: FileKind | null;
  category: number | null;
  tag: string | null;
  site: string | null;
}

export const NO_FILTER: Filter = { kind: null, category: null, tag: null, site: null };

export type SortKey = 'added' | 'name' | 'site' | 'size' | 'progress' | 'status';

export interface Sort {
  by: SortKey;
  down: boolean;
}

export const NEWEST: Sort = { by: 'added', down: true };

interface DockState {
  phase: 'loading' | 'ready' | 'broken';
  problem: string | null;
  version: string;
  settings: Settings | null;
  folder: string;
  gate: Gate;
  networks: NetworkReport;
  downloads: Download[];
  extractions: Extraction[];
  unpacking: Unpacking;
  order: Order;
  activity: readonly Activity[] | null;
  page: Page;
  automationPart: AutomationPart;
  settingsPart: SettingsPart;
  view: View;
  filter: Filter;
  sort: Sort;
  search: string;
  adding: string | null;
  pluginOffer: PluginOffer | null;
  selected: number | null;
  chosen: ReadonlySet<number>;
  detailsOpen: boolean;
  browserSeen: number | null;
  placing: number[];
  setPlacing: (ids: number[]) => void;
  asking: number | null;
  unlocking: number | null;
  renaming: number | null;
  setPage: (page: Page) => void;
  openSettings: (part: SettingsPart) => void;
  setView: (view: View) => void;
  setFilter: (change: Partial<Filter>) => void;
  setSort: (sort: Sort) => void;
  openAutomation: (part: AutomationPart) => void;
  setAdding: (text: string | null) => void;
  setPluginOffer: (offer: PluginOffer | null) => void;
  setSearch: (search: string) => void;
  select: (id: number | null) => void;
  choose: (ids: readonly number[], selected: number | null) => void;
  showDetails: (open: boolean) => void;
  setAsking: (id: number | null) => void;
  setUnlocking: (id: number | null) => void;
  setRenaming: (id: number | null) => void;
  changeSettings: (change: Partial<Settings>) => Promise<void>;
}

export const useDock = create<DockState>((set, get) => ({
  phase: 'loading',
  problem: null,
  version: '',
  settings: null,
  folder: '',
  gate: { state: 'open', opensInDays: null, opensAt: null },
  networks: { networks: [], notes: [] },
  downloads: [],
  extractions: [],
  unpacking: gather([]),
  order: { categories: [], rules: [] },
  activity: null,
  page: 'overview',
  automationPart: 'categories',
  settingsPart: 'downloads',
  view: 'all',
  filter: NO_FILTER,
  sort: NEWEST,
  search: '',
  adding: null,
  pluginOffer: null,
  selected: null,
  chosen: new Set(),
  detailsOpen: false,
  browserSeen: null,
  placing: [],
  setPlacing: (placing) => set({ placing }),
  asking: null,
  unlocking: null,
  renaming: null,
  setPage: (page) => set({ page }),
  openSettings: (settingsPart) => set({ page: 'settings', settingsPart }),
  setView: (view) => set({ page: 'downloads', view, selected: null, chosen: new Set() }),
  setFilter: (change) =>
    set((state) => ({
      filter: { ...state.filter, ...change },
      selected: null,
      chosen: new Set(),
    })),
  setSort: (sort) => set({ sort }),
  openAutomation: (automationPart) => set({ page: 'automation', automationPart }),
  setAdding: (adding) => set({ adding }),
  setPluginOffer: (pluginOffer) => set({ pluginOffer }),
  setSearch: (search) => set(search ? { search, page: 'downloads' } : { search }),
  select: (selected) => set({ selected, chosen: new Set(selected === null ? [] : [selected]) }),
  choose: (ids, selected) => set({ chosen: new Set(ids), selected }),
  showDetails: (detailsOpen) => set({ detailsOpen }),
  setAsking: (asking) => set({ asking }),
  setUnlocking: (unlocking) => set({ unlocking }),
  setRenaming: (renaming) => set({ renaming }),
  changeSettings: async (change) => {
    const before = get().settings;
    if (!before) return;
    set({ settings: { ...before, ...change } });
    try {
      set({ settings: await ask(commands.saveSettings({ ...before, ...change })) });
    } catch (error) {
      set({ settings: before });
      throw error;
    }
  },
}));

export function belongs(download: Download, view: View): boolean {
  switch (view) {
    case 'all':
      return true;
    case 'active':
      return ['connecting', 'active', 'verifying'].includes(download.status);
    case 'queued':
      return download.status === 'queued';
    case 'paused':
      return download.status === 'paused';
    case 'done':
      return download.status === 'completed' || download.status === 'seeding';
    case 'failed':
      return download.status === 'failed';
    case 'favorites':
      return download.favorite;
  }
}

export function passes(download: Download, filter: Filter): boolean {
  if (filter.kind !== null && kindOf(download) !== filter.kind) return false;
  if (filter.category !== null && (download.category ?? NO_CATEGORY) !== filter.category) {
    return false;
  }
  if (filter.tag !== null && !download.tags.includes(filter.tag)) return false;
  return filter.site === null || host(download.url) === filter.site;
}

const STATES: readonly Download['status'][] = [
  'active',
  'connecting',
  'verifying',
  'queued',
  'paused',
  'failed',
  'seeding',
  'completed',
];

const words = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });

function shareOf({ status, doneBytes, totalBytes }: Download): number {
  if (status === 'completed' || status === 'seeding') return 1;
  return totalBytes ? doneBytes / totalBytes : 0;
}

const COMPARE: Record<SortKey, (a: Download, b: Download) => number> = {
  added: (a, b) => a.id - b.id,
  name: (a, b) => words.compare(a.name, b.name),
  site: (a, b) => words.compare(host(a.url), host(b.url)),
  size: (a, b) => (a.totalBytes ?? -1) - (b.totalBytes ?? -1),
  progress: (a, b) => shareOf(a) - shareOf(b),
  status: (a, b) => STATES.indexOf(a.status) - STATES.indexOf(b.status),
};

export function sorted(downloads: readonly Download[], { by, down }: Sort): Download[] {
  const compare = COMPARE[by];
  return downloads.toSorted((a, b) => (down ? compare(b, a) : compare(a, b)) || b.id - a.id);
}

const RANK = { high: 0, normal: 1, low: 2 } as const;

function newestFirst(a: { id: number }, b: { id: number }): number {
  return b.id - a.id;
}

export function nextFirst(a: Download, b: Download): number {
  return RANK[a.priority] - RANK[b.priority] || a.position - b.position || a.id - b.id;
}

export function merge(current: Download[], changed: Download[]): Download[] {
  if (changed.length === 0) return current;
  const updates = new Map(changed.map((download) => [download.id, download]));
  const next = current.map((download) => {
    const update = updates.get(download.id);
    if (!update) return download;
    updates.delete(download.id);
    return update;
  });
  if (updates.size > 0) {
    next.push(...updates.values());
    next.sort(newestFirst);
  }
  return next;
}

function withExtractions(extractions: Extraction[]): Pick<DockState, 'extractions' | 'unpacking'> {
  return { extractions, unpacking: gather(extractions) };
}

type News = Extract<AppEvent, { type: 'notice' | 'caught' }>;

const listeners = new Set<(news: News) => void>();

export function onNews(hear: (news: News) => void): () => void {
  listeners.add(hear);
  return () => listeners.delete(hear);
}

function apply(event: AppEvent): void {
  switch (event.type) {
    case 'changed': {
      const before = new Map(useDock.getState().downloads.map(({ id, status }) => [id, status]));
      const finished = event.downloads.filter(({ id, status }) => {
        const last = before.get(id);
        return status === 'completed' && last !== undefined && last !== 'completed';
      });
      useDock.setState((state) => ({ downloads: merge(state.downloads, event.downloads) }));
      celebrate(
        'finished',
        finished.map((download) => download.id),
      );
      if (finished.length > 0) void loadHistory();
      return;
    }
    case 'removed': {
      const gone = new Set(event.ids);
      useDock.setState((state) => ({
        downloads: state.downloads.filter((download) => !gone.has(download.id)),
        selected: state.selected !== null && gone.has(state.selected) ? null : state.selected,
        chosen: new Set([...state.chosen].filter((id) => !gone.has(id))),
        ...withExtractions(
          state.extractions.map((extraction) =>
            extraction.download !== null && gone.has(extraction.download)
              ? { ...extraction, download: null }
              : extraction,
          ),
        ),
      }));
      return;
    }
    case 'extraction': {
      const { extraction } = event;
      const { extractions } = useDock.getState();
      const at = extractions.findIndex(({ id }) => id === extraction.id);
      const before = extractions[at];
      useDock.setState(
        withExtractions(
          before
            ? extractions.with(at, extraction)
            : [extraction, ...extractions].toSorted(newestFirst),
        ),
      );
      if (extraction.state === 'done' && before?.state !== 'done') {
        celebrate('unpacked', [extraction.id]);
      }
      return;
    }
    case 'extraction_removed':
      useDock.setState((state) =>
        withExtractions(state.extractions.filter(({ id }) => id !== event.id)),
      );
      return;
    case 'order':
      useDock.setState({ order: event.order });
      return;
    case 'activity':
      useDock.setState(({ activity }) => ({
        activity: activity && [...event.entries.toReversed(), ...activity],
      }));
      return;
    case 'activity_undone': {
      const now = Date.now();
      useDock.setState(({ activity }) => ({
        activity:
          activity?.map((entry) =>
            entry.batch === event.batch && entry.undoneAt === null
              ? { ...entry, undoneAt: now }
              : entry,
          ) ?? null,
      }));
      return;
    }
    case 'asks':
      useDock.setState((state) => ({ placing: [...new Set([...state.placing, ...event.ids])] }));
      return;
    case 'browser':
      useDock.setState({ browserSeen: Date.now() });
      return;
    case 'notice':
    case 'caught':
      for (const hear of listeners) hear(event);
      return;
    case 'settings':
      useDock.setState({ settings: event.settings });
      return;
    case 'gate':
      useDock.setState({ gate: event.gate });
      return;
    case 'networks':
      useDock.setState({ networks: event.report });
      return;
    case 'traffic':
      recordTraffic(event.traffic);
      return;
  }
}

async function load(): Promise<void> {
  try {
    const snapshot = await ask(commands.snapshot());
    useDock.setState({
      phase: 'ready',
      problem: null,
      version: snapshot.version,
      settings: snapshot.settings,
      folder: snapshot.folder,
      gate: snapshot.gate,
      networks: snapshot.networks,
      order: snapshot.order,
      downloads: snapshot.downloads.toSorted(newestFirst),
      ...withExtractions(snapshot.extractions.toSorted(newestFirst)),
    });
  } catch (error) {
    useDock.setState({
      phase: 'broken',
      problem: error instanceof Error ? error.message : String(error),
    });
  }
}

export async function connect(): Promise<void> {
  await events.dockEvent.listen((event) => apply(event.payload));
  await events.dockResync.listen(() => void load());
  await Promise.all([load(), loadHistory()]);
}
