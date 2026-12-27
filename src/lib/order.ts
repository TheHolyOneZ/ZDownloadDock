import type {
  Action,
  Activity,
  Category,
  CategoryPlan,
  Change,
  Condition,
  DownloadKind,
  FileKind,
  Order,
  Priority,
  RulePlan,
  Test,
  TextMatch,
} from './bindings';
import { bytes, plural, speed } from './format';
import { endingsOf, KIND_NAMES } from './kinds';

export const SOURCES: Record<DownloadKind, string> = {
  http: 'a website',
  ftp: 'an FTP server',
  sftp: 'an SFTP server',
  torrent: 'a torrent',
  stream: 'a video stream',
};

const TEXT_MATCHES: Record<TextMatch, string> = {
  contains: 'contains',
  begins: 'begins with',
  ends: 'ends with',
  pattern: 'fits',
};

export const PRIORITY_NAMES: Record<Priority, string> = {
  high: 'High',
  normal: 'Normal',
  low: 'Low',
};

export const TEMPLATES: readonly { name: string; icon: string; kind: FileKind }[] = [
  { name: 'Video', icon: 'video', kind: 'video' },
  { name: 'Music', icon: 'music', kind: 'music' },
  { name: 'Images', icon: 'image', kind: 'images' },
  { name: 'Documents', icon: 'document', kind: 'documents' },
  { name: 'Archives', icon: 'archive', kind: 'archives' },
  { name: 'Programs', icon: 'program', kind: 'programs' },
];

export function templatePlan({ name, icon, kind }: (typeof TEMPLATES)[number]): CategoryPlan {
  return { name, icon, folder: name, endings: endingsOf(kind), sites: [], extract: null };
}

export const EMPTY_CATEGORY: CategoryPlan = {
  name: '',
  icon: 'folder',
  folder: null,
  endings: [],
  sites: [],
  extract: null,
};

export const EMPTY_RULE: RulePlan = {
  name: '',
  enabled: true,
  all: true,
  conditions: [{ not: false, test: { about: 'ending', endings: [] } }],
  actions: [{ does: 'folder', path: '' }],
};

export function list(words: readonly string[], last = 'or', most = 4): string {
  if (words.length > most) {
    return `${words.slice(0, most).join(', ')} ${last === 'or' ? 'or' : 'and'} ${words.length - most} more`;
  }
  const [final, ...before] = words.toReversed();
  return before.length === 0 ? (final ?? '') : `${before.toReversed().join(', ')} ${last} ${final}`;
}

export function categoryName(id: number | null, { categories }: Order): string {
  if (id === null) return 'no category';
  return categories.find((category) => category.id === id)?.plan.name ?? 'a deleted category';
}

const NOT_MATCHES: Record<TextMatch, string> = {
  contains: 'does not contain',
  begins: 'does not begin with',
  ends: 'does not end with',
  pattern: 'does not fit',
};

function describeTest(test: Test, not: boolean): string {
  const is = not ? 'is not' : 'is';
  switch (test.about) {
    case 'name':
      return `the name ${(not ? NOT_MATCHES : TEXT_MATCHES)[test.how]} “${list(test.words)}”`;
    case 'link':
      return `the link ${(not ? NOT_MATCHES : TEXT_MATCHES)[test.how]} “${list(test.words)}”`;
    case 'ending':
      return `it ${is} a ${list(test.endings.map((ending) => `.${ending}`))} file`;
    case 'type':
      return `the type ${is} ${list(test.kinds.map((kind) => KIND_NAMES[kind].toLowerCase()))}`;
    case 'site':
      return `it ${not ? 'does not come' : 'comes'} from ${list(test.sites)}`;
    case 'source':
      return `it ${not ? 'does not come' : 'comes'} from ${list(test.kinds.map((kind) => SOURCES[kind]))}`;
    case 'size': {
      const { atLeast, atMost } = test;
      const size =
        atLeast !== null && atMost !== null
          ? `between ${bytes(atLeast)} and ${bytes(atMost)}`
          : atLeast !== null
            ? `at least ${bytes(atLeast)}`
            : `at most ${bytes(atMost ?? 0)}`;
      return `it ${is} ${size}`;
    }
  }
}

function describeAction(action: Action, order: Order): string {
  switch (action.does) {
    case 'folder':
      return `save it in ${action.path}`;
    case 'category':
      return `put it into ${categoryName(action.id, order)}`;
    case 'tags':
      return `tag it ${list(action.tags, 'and')}`;
    case 'rename':
      return `name it ${action.to}`;
    case 'priority':
      return `give it ${action.priority} priority`;
    case 'speed_limit':
      return `limit it to ${speed(action.limit)}`;
    case 'connections':
      return `use ${plural(action.most, 'connection')}`;
    case 'network':
      return 'use a certain network';
    case 'extract':
      return action.extract ? 'extract it' : 'do not extract it';
    case 'extract_to':
      return `extract it into ${action.path}`;
    case 'remove_archive':
      return action.remove ? 'delete the archive afterwards' : 'keep the archive';
    case 'pause':
      return 'pause it';
  }
}

export function describeConditions(conditions: readonly Condition[], all: boolean): string {
  return list(
    conditions.map(({ test, not }) => describeTest(test, not)),
    all ? 'and' : 'or',
    6,
  );
}

export function describeRule(rule: RulePlan, order: Order): { when: string; what: string } {
  return {
    when: `If ${describeConditions(rule.conditions, rule.all)}`,
    what: list(
      rule.actions.map((action) => describeAction(action, order)),
      'and',
      8,
    ),
  };
}

export function describeCategory({ endings, sites }: CategoryPlan): string {
  const files = endings.length > 0 ? list(endings.map((ending) => `.${ending}`)) : '';
  const from = sites.length > 0 ? `from ${list(sites)}` : '';
  if (!files && !from) return 'Only by hand or by a rule';
  return [files || 'Everything', from].filter(Boolean).join(' ');
}

export function describeChange(change: Change, order: Order): string {
  switch (change.what) {
    case 'folder':
      return `Folder: ${change.to}`;
    case 'name':
      return `Name: ${change.to}`;
    case 'category':
      return change.to === null
        ? `Taken out of ${categoryName(change.from, order)}`
        : `Category: ${categoryName(change.to, order)}`;
    case 'tags':
      return [
        change.added.length > 0 && `Tagged ${list(change.added, 'and')}`,
        change.removed.length > 0 && `Tag ${list(change.removed, 'and')} removed`,
      ]
        .filter(Boolean)
        .join(', ');
    case 'priority':
      return `Priority: ${change.to}`;
    case 'paused':
      return 'Paused';
    case 'options': {
      const { from, to } = change;
      const words = [
        from.speedLimit !== to.speedLimit &&
          `Limit: ${to.speedLimit === null ? 'none' : speed(to.speedLimit)}`,
        from.connections !== to.connections && `Connections: ${to.connections ?? 'default'}`,
        from.network !== to.network && 'Network changed',
        from.extract !== to.extract && `Extract: ${to.extract ? 'yes' : 'no'}`,
        from.extractTo !== to.extractTo && `Extracted into ${to.extractTo ?? 'the usual folder'}`,
        from.removeArchive !== to.removeArchive &&
          (to.removeArchive ? 'Archive deleted afterwards' : 'Archive kept'),
      ];
      return words.filter(Boolean).join(', ') || 'Options changed';
    }
  }
}

export interface Batch {
  id: number;
  at: number;
  because: readonly string[];
  entries: readonly Activity[];
  undone: boolean;
}

export function batches(activity: readonly Activity[]): Batch[] {
  const found = new Map<number, Activity[]>();
  for (const entry of activity) {
    const known = found.get(entry.batch);
    if (known) known.push(entry);
    else found.set(entry.batch, [entry]);
  }
  return [...found].map(([id, entries]) => ({
    id,
    at: entries[0]?.at ?? 0,
    because: [...new Set(entries.flatMap((entry) => entry.because))],
    entries,
    undone: entries.every((entry) => entry.undoneAt !== null),
  }));
}

export function countIn(id: Category['id'], downloads: readonly { category: number | null }[]) {
  return downloads.reduce((sum, { category }) => sum + Number(category === id), 0);
}
