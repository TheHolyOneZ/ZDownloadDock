import { hello, NotRunning, show } from './bridge';
import { make, part } from './dom';
import { change, endingsIn, LOGIN_NEEDS, onSite, read, recent, siteOf } from './options';

const MEGA = 1_000_000;

const state = part('state');
const help = part('help');

async function look(): Promise<void> {
  try {
    const app = await hello();
    state.textContent = `Connected, version ${app.version}`;
    state.dataset.good = 'yes';
    help.hidden = true;
  } catch (error) {
    const asleep = error instanceof NotRunning;
    state.textContent = asleep ? 'Ready, it starts when needed' : 'Not connected';
    state.dataset.good = asleep ? 'yes' : 'no';
    help.hidden = asleep;
  }
  await chrome.action.setBadgeText({ text: '' });
}

async function drawRecent(): Promise<void> {
  const all = await recent();
  part('recent').hidden = all.length === 0;
  part('recent-list').replaceChildren(
    ...all.map(({ name, taken, note }) => {
      const row = make('li', taken ? '' : 'kept');
      const title = make('strong', '', name || 'A download');
      title.title = name;
      row.append(title, make('small', '', note));
      return row;
    }),
  );
}

async function start(): Promise<void> {
  const [options, [tab]] = await Promise.all([
    read(),
    chrome.tabs.query({ active: true, currentWindow: true }),
  ]);
  const take = part<HTMLInputElement>('take');
  const here = part<HTMLInputElement>('here');
  const login = part<HTMLInputElement>('login');
  const smallest = part<HTMLInputElement>('smallest');
  const only = part<HTMLInputElement>('only');
  const never = part<HTMLInputElement>('never');
  const site = siteOf(tab?.url);

  take.checked = options.take;
  take.addEventListener('change', () => void change({ take: take.checked }));

  if (site) {
    part('here-row').hidden = false;
    part('here-name').textContent = `Also on ${site}`;
    here.checked = !onSite(tab?.url, options.sites);
    here.addEventListener('change', async () => {
      const { sites } = await read();
      const others = sites.filter((known) => known !== site && !site.endsWith(`.${known}`));
      await change({ sites: here.checked ? others : [...others, site] });
    });
  }

  login.checked = options.login && (await chrome.permissions.contains(LOGIN_NEEDS));
  login.addEventListener('change', async () => {
    const granted = login.checked && (await chrome.permissions.request(LOGIN_NEEDS));
    login.checked = granted;
    await change({ login: granted });
  });

  smallest.value = options.smallest > 0 ? String(options.smallest / MEGA) : '';
  smallest.addEventListener('change', () => {
    const size = Number(smallest.value.replace(',', '.'));
    void change({ smallest: Number.isFinite(size) && size > 0 ? Math.round(size * MEGA) : 0 });
  });
  only.value = options.only.join(' ');
  only.addEventListener('change', () => void change({ only: endingsIn(only.value) }));
  never.value = options.never.join(' ');
  never.addEventListener('change', () => void change({ never: endingsIn(never.value) }));

  part('open').addEventListener('click', () => {
    void show().then(() => window.close(), look);
  });
  part('links').addEventListener('click', () => {
    if (tab?.id === undefined) return;
    void chrome.tabs
      .create({ url: chrome.runtime.getURL(`links.html?tab=${tab.id}`), index: tab.index + 1 })
      .then(() => window.close());
  });
}

void start();
void look();
void drawRecent();
chrome.storage.local.onChanged.addListener((changes) => {
  if (changes.recent) void drawRecent();
});
