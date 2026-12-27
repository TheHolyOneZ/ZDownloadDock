import { access, cp, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

const ROOT = new URL('../', import.meta.url);
const SOURCE = fileURLToPath(new URL('extension/', ROOT));
const OUT = new URL('dist-extension/', ROOT);
const KEY =
  'MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAyy0hpKDQGq4uoG+AH4f8HCH2x5plnx9kfQ8Wv0ejjxNNxz91p/Ri2C4aqkYE8v/c4h44Jqn/2JnmQM6ptJkX9syHr4pULd9MztXpRWbByEcs+c9+DmX3mIpXjQMd3R2Sm4cuGQ8AHxepLCH8W06WV1GnptiO23WRjCo8EZALUuTEYZCmiYe6MuwBzjXN0MluQdtLdFx34f/1dC62MyJTeINxbOHEIpg4cGmdh25pKLClBNI6YUFgaNPVWoI2oXgFkZz6xA3rkH/4snHiCCChO4h4nBERa20lpKevoJPyQ9DyNsB3I5YRGx6AjE3yHqyqav9iOMOXj9W8En7wMovmjwIDAQAB';
const SIZES = [16, 32, 48, 128];

const { version } = JSON.parse(await readFile(new URL('package.json', ROOT), 'utf8'));

function manifest(firefox) {
  const icons = Object.fromEntries(SIZES.map((size) => [size, `icons/${size}.png`]));
  return {
    manifest_version: 3,
    name: 'ZDownloadDock',
    version,
    description: 'Hands downloads and links to the ZDownloadDock app on this computer.',
    homepage_url: 'https://zsync.eu/zdownloaddock/',
    icons,
    action: { default_popup: 'popup.html', default_title: 'ZDownloadDock', default_icon: icons },
    background: firefox
      ? { scripts: ['background.js'], type: 'module' }
      : { service_worker: 'background.js', type: 'module' },
    permissions: [
      'activeTab',
      'contextMenus',
      'downloads',
      'nativeMessaging',
      'scripting',
      'storage',
    ],
    optional_permissions: ['cookies'],
    optional_host_permissions: ['<all_urls>'],
    ...(firefox
      ? {
          browser_specific_settings: {
            gecko: {
              id: 'extension@zdownloaddock.zsync.eu',
              strict_min_version: '128.0',
              data_collection_permissions: { required: ['none'] },
            },
          },
        }
      : { key: KEY, minimum_chrome_version: '121' }),
  };
}

await rm(OUT, { recursive: true, force: true });
const built = new URL('built/', OUT);
await build({
  root: SOURCE,
  configFile: false,
  logLevel: 'warn',
  base: './',
  build: {
    outDir: fileURLToPath(built),
    emptyOutDir: true,
    minify: false,
    modulePreload: false,
    target: 'es2023',
    rolldownOptions: {
      input: {
        popup: `${SOURCE}popup.html`,
        links: `${SOURCE}links.html`,
        background: `${SOURCE}src/background.ts`,
      },
      output: { entryFileNames: '[name].js', assetFileNames: 'assets/[name][extname]' },
    },
  },
});
for (const browser of ['chromium', 'firefox']) {
  const folder = new URL(`${browser}/`, OUT);
  await mkdir(folder, { recursive: true });
  await cp(built, folder, { recursive: true });
  await cp(new URL('extension/icons/', ROOT), new URL('icons/', folder), { recursive: true });
  const text = JSON.stringify(manifest(browser === 'firefox'), null, 2);
  await writeFile(new URL('manifest.json', folder), `${text}\n`);
}
await rm(built, { recursive: true, force: true });

const app = new URL('dist/', ROOT);
const isBuilt = await access(app).then(
  () => true,
  () => false,
);
if (isBuilt) {
  await rm(new URL('extension/', app), { recursive: true, force: true });
  const root = fileURLToPath(OUT);
  const all = await readdir(OUT, { recursive: true, withFileTypes: true });
  const pack = {};
  for (const one of all.filter((entry) => entry.isFile())) {
    const path = join(one.parentPath, one.name);
    pack[relative(root, path).replaceAll('\\', '/')] = await readFile(path, 'base64');
  }
  await writeFile(new URL('extension.json', app), JSON.stringify(pack));
}
