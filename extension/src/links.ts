import { add, categories } from './bridge';
import { make, part } from './dom';
import { read } from './options';
import { headersFor } from './visit';

const MOST = 5000;
const FILES =
  /\.(zip|rar|7z|tar|gz|bz2|xz|zst|iso|img|exe|msi|deb|rpm|appimage|dmg|apk|pdf|epub|docx?|xlsx?|pptx?|mp4|mkv|avi|mov|webm|mp3|flac|ogg|opus|wav|m4a|jpe?g|png|gif|webp|svg|torrent|m3u8|mpd|\d{3}|r\d\d)$/i;

interface Found {
  url: string;
  text: string;
}

interface Line extends Found {
  file: boolean;
  chosen: boolean;
}

function linksOfPage(): { url: string; title: string; links: Found[] } {
  const clean = (text: string | null) => (text ?? '').replace(/\s+/g, ' ').trim().slice(0, 200);
  const links = [...document.links].map((link) => ({
    url: link.href,
    text: clean(link.textContent),
  }));
  const media = [...document.querySelectorAll<HTMLMediaElement>('video[src], audio[src]')];
  const streams = performance
    .getEntriesByType('resource')
    .filter(({ name }) => /^https?:[^?#]*\.(m3u8|mpd)([?#]|$)/i.test(name));
  return {
    url: location.href,
    title: document.title,
    links: [
      ...streams.map(({ name }) => ({ url: name, text: document.title })),
      ...links,
      ...media.map((one) => ({ url: one.src, text: '' })),
    ],
  };
}

function nameOf(url: string): string {
  if (url.startsWith('magnet:')) return new URLSearchParams(url.slice(8)).get('dn') ?? 'Magnet';
  try {
    const { pathname, hostname } = new URL(url);
    return decodeURIComponent(pathname.split('/').findLast(Boolean) ?? '') || hostname;
  } catch {
    return url;
  }
}

const list = part<HTMLUListElement>('list');
const search = part<HTMLInputElement>('search');
const files = part<HTMLInputElement>('files');
const send = part<HTMLButtonElement>('send');
const all = part<HTMLButtonElement>('all');
const place = part<HTMLSelectElement>('category');
const note = part('note');

let lines: Line[] = [];
let page = '';

function shown(): Line[] {
  const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
  return lines.filter(
    (line) =>
      (!files.checked || line.file) &&
      words.every((word) => `${line.url} ${line.text}`.toLowerCase().includes(word)),
  );
}

function count(): void {
  const amount = lines.filter((line) => line.chosen).length;
  send.textContent = amount === 1 ? 'Download 1 link' : `Download ${amount} links`;
  send.disabled = amount === 0;
  const visible = shown();
  all.textContent = visible.every((line) => line.chosen) ? 'Select none' : 'Select all';
  all.disabled = visible.length === 0;
}

function draw(): void {
  const visible = shown();
  list.replaceChildren(
    ...visible.map((line) => {
      const row = make('li');
      const label = make('label', 'row');
      const box = make('input');
      box.type = 'checkbox';
      box.checked = line.chosen;
      box.addEventListener('change', () => {
        line.chosen = box.checked;
        count();
      });
      const words = make('span', 'words');
      words.append(make('strong', '', nameOf(line.url)), make('small', '', line.url));
      words.title = line.text || line.url;
      label.append(box, words);
      row.append(label);
      return row;
    }),
  );
  note.textContent = visible.length === 0 ? 'No link fits.' : '';
  count();
}

async function submit(): Promise<void> {
  send.disabled = true;
  const options = await read();
  const chosen = lines.filter((line) => line.chosen);
  const category = Number(place.value) || null;
  const own = new URL(page).host;
  const [near, far] = [
    chosen.filter(({ url }) => URL.canParse(url) && new URL(url).host === own),
    chosen.filter(({ url }) => !URL.canParse(url) || new URL(url).host !== own),
  ];
  try {
    let added = 0;
    for (const [group, login] of [[near, options.login] as const, [far, false] as const]) {
      if (group.length === 0) continue;
      const headers = await headersFor(group[0]?.url ?? page, page, { ...options, login });
      const answer = await add(
        group.map(({ url }) => url),
        { headers, category },
      );
      added += answer.downloads.length;
    }
    for (const line of chosen) line.chosen = false;
    draw();
    note.textContent = added === 1 ? '1 download added.' : `${added} downloads added.`;
  } catch (error) {
    note.textContent = error instanceof Error ? error.message : String(error);
    count();
  }
}

async function start(): Promise<void> {
  const tab = Number(new URLSearchParams(location.search).get('tab'));
  try {
    const [answer] = await chrome.scripting.executeScript({
      target: { tabId: tab },
      func: linksOfPage,
    });
    const found = answer?.result;
    if (!found) throw new Error('nothing');
    page = found.url;
    part('page').textContent = found.title || found.url;
    const known = new Set<string>();
    for (const link of found.links) {
      if (known.has(link.url) || !/^(https?|ftps?|sftp|magnet):/i.test(link.url)) continue;
      known.add(link.url);
      const path = link.url.split(/[?#]/)[0] ?? link.url;
      const file = link.url.startsWith('magnet:') || FILES.test(path);
      lines.push({ ...link, file, chosen: false });
      if (lines.length >= MOST) break;
    }
    files.checked = lines.some((line) => line.file);
  } catch {
    note.textContent = 'The browser does not let extensions look at this page.';
    lines = [];
    return;
  }
  draw();
  const known = await categories().catch(() => []);
  place.hidden = known.length === 0;
  for (const { id, plan } of known) place.append(new Option(plan.name, String(id)));
}

search.addEventListener('input', draw);
files.addEventListener('change', draw);
all.addEventListener('click', () => {
  const visible = shown();
  const on = !visible.every((line) => line.chosen);
  for (const line of visible) line.chosen = on;
  draw();
});
send.addEventListener('click', () => void submit());
void start();
