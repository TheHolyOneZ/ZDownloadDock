import { add, begin, hello, NotConnected, takeOver } from './bridge';
import { type Item, read, remember, wanted } from './options';
import { headersFor } from './visit';

const LINK = 'link';
const MEDIA = 'media';
const SELECTION = 'selection';
const PAGE = 'page';

function sign(text: string, title: string): void {
  void chrome.action.setBadgeBackgroundColor({ color: '#ff998f' });
  void chrome.action.setBadgeText({ text });
  void chrome.action.setTitle({ title });
}

function allGood(): void {
  void chrome.action.setBadgeText({ text: '' });
  void chrome.action.setTitle({ title: 'ZDownloadDock' });
}

function nameOf(item: chrome.downloads.DownloadItem): string {
  const saved = item.filename.split(/[/\\]/).pop();
  if (saved) return saved;
  try {
    return decodeURIComponent(new URL(item.finalUrl || item.url).pathname.split('/').pop() ?? '');
  } catch {
    return '';
  }
}

function describe(item: chrome.downloads.DownloadItem): Item {
  const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize;
  return {
    url: item.finalUrl || item.url,
    name: nameOf(item),
    size: size > 0 ? size : null,
    page: item.referrer || undefined,
    incognito: item.incognito,
    byExtension: Boolean(item.byExtensionId),
  };
}

async function handOver(download: chrome.downloads.DownloadItem): Promise<void> {
  const item = describe(download);
  const options = await read();
  if (!wanted(item, options)) return;
  try {
    const headers = await headersFor(item.url, item.page, options);
    const expected = { size: item.size, media: download.mime || null };
    const { id, waits } = await takeOver(item.url, expected, { headers });
    allGood();
    await dismiss(download.id);
    await begin(id).catch(() => undefined);
    await remember({ name: item.name, taken: true, note: waits ?? 'Taken over by the app' });
  } catch (error) {
    const lost = error instanceof NotConnected;
    if (lost) sign('!', 'ZDownloadDock is not connected to this browser');
    const why = error instanceof Error ? error.message : String(error);
    const note = lost
      ? 'The browser kept it: the app is not connected'
      : `The browser kept it: ${why}`;
    await remember({ name: item.name, taken: false, note });
  }
}

async function dismiss(id: number): Promise<void> {
  await chrome.downloads.cancel(id).catch(() => undefined);
  const [left] = await chrome.downloads.search({ id });
  if (left?.state === 'complete') await chrome.downloads.removeFile(id).catch(() => undefined);
  await chrome.downloads.erase({ id }).catch(() => undefined);
}

if (chrome.downloads.onDeterminingFilename) {
  chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
    void handOver(item).then(() => suggest());
    return true;
  });
} else {
  chrome.downloads.onCreated.addListener((item) => {
    if (item.state !== 'in_progress') return;
    void handOver(item);
  });
}

async function send(links: readonly string[], page: string | undefined): Promise<void> {
  const options = await read();
  for (const link of links) {
    const headers = await headersFor(link, page, options);
    try {
      await add([link], { headers });
      allGood();
    } catch (error) {
      sign('!', error instanceof Error ? error.message : String(error));
      return;
    }
  }
}

function selectedLinks(): string[] {
  const selection = window.getSelection();
  if (!selection) return [];
  return [...document.links]
    .filter((link) => selection.containsNode(link, true))
    .map((link) => link.href);
}

function openLinks(tab: chrome.tabs.Tab | undefined): void {
  if (tab?.id === undefined) return;
  const page = `links.html?tab=${tab.id}`;
  void chrome.tabs.create({ url: chrome.runtime.getURL(page), index: tab.index + 1 });
}

const greet = () => void hello().catch(() => undefined);

chrome.runtime.onStartup.addListener(greet);
chrome.runtime.onInstalled.addListener(() => {
  greet();
  chrome.contextMenus.removeAll(() => {
    const menu = (
      id: string,
      title: string,
      contexts: [`${chrome.contextMenus.ContextType}`, ...`${chrome.contextMenus.ContextType}`[]],
    ) => chrome.contextMenus.create({ id, title, contexts });
    menu(LINK, 'Download with ZDownloadDock', ['link']);
    menu(MEDIA, 'Download this with ZDownloadDock', ['image', 'video', 'audio']);
    menu(SELECTION, 'Download the selected links', ['selection']);
    menu(PAGE, 'Links on this page', ['page']);
  });
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId === LINK && info.linkUrl) void send([info.linkUrl], info.pageUrl);
  if (info.menuItemId === MEDIA && info.srcUrl) void send([info.srcUrl], info.pageUrl);
  if (info.menuItemId === PAGE) openLinks(tab);
  if (info.menuItemId === SELECTION && tab?.id !== undefined) {
    void chrome.scripting
      .executeScript({ target: { tabId: tab.id }, func: selectedLinks })
      .then(([found]) => send([...new Set(found?.result ?? [])], info.pageUrl))
      .catch(() => sign('!', 'This page does not let extensions look at it'));
  }
});
