import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const ID = 'eu.zsync.zdownloaddock';
const RUNTIME = 'org.gnome.Platform';
const BRANCH = '51';
const RIGHTS = [
  '--share=network',
  '--share=ipc',
  '--socket=wayland',
  '--socket=fallback-x11',
  '--device=dri',
  '--filesystem=home',
  '--filesystem=/media',
  '--filesystem=/run/media',
  '--filesystem=/mnt',
  '--talk-name=org.freedesktop.Notifications',
  '--talk-name=org.freedesktop.secrets',
  '--talk-name=org.freedesktop.FileManager1',
  '--talk-name=org.freedesktop.PowerManagement.Inhibit',
  '--talk-name=org.gnome.SessionManager',
  '--talk-name=org.kde.StatusNotifierWatcher',
  '--system-talk-name=org.freedesktop.NetworkManager',
  '--system-talk-name=org.freedesktop.login1',
];

const [from, out] = process.argv.slice(2);
if (!from || !out) throw new Error('Use: node .github/release/flatpak.mjs <unpacked usr folder> <output folder>');

function run(program, args) {
  const done = spawnSync(program, args, { stdio: 'inherit' });
  if (done.status !== 0) throw new Error(`${program} ${args.join(' ')} failed`);
}

mkdirSync(out, { recursive: true });
const work = mkdtempSync(resolve(out, 'flatpak-'));
const [app, repo] = [join(work, 'app'), join(work, 'repo')];
run('flatpak', ['build-init', app, ID, RUNTIME, RUNTIME, BRANCH]);
const files = join(app, 'files');
for (const name of ['zdownloaddock', 'zdd']) cpSync(join(from, 'bin', name), join(files, 'bin', name));
if (existsSync(join(from, 'lib'))) cpSync(join(from, 'lib'), join(files, 'lib'), { recursive: true });
for (const size of ['32x32', '128x128', '256x256@2']) {
  const place = join(files, 'share/icons/hicolor', size, 'apps');
  mkdirSync(place, { recursive: true });
  cpSync(join(from, 'share/icons/hicolor', size, 'apps/zdownloaddock.png'), join(place, `${ID}.png`));
}
mkdirSync(join(files, 'share/applications'), { recursive: true });
const entry = readFileSync(join(from, 'share/applications/ZDownloadDock.desktop'), 'utf8');
writeFileSync(
  join(files, 'share/applications', `${ID}.desktop`),
  entry.replace('Icon=zdownloaddock', `Icon=${ID}`),
);
mkdirSync(join(files, 'share/metainfo'), { recursive: true });
const about = readFileSync(join(from, 'share/metainfo', `${ID}.metainfo.xml`), 'utf8');
writeFileSync(
  join(files, 'share/metainfo', `${ID}.metainfo.xml`),
  about.replace('ZDownloadDock.desktop', `${ID}.desktop`),
);
run('flatpak', ['build-finish', app, '--command=zdownloaddock', ...RIGHTS]);
run('flatpak', ['build-export', '--no-update-summary', repo, app]);
const bundle = resolve(out, 'ZDownloadDock_x64.flatpak');
run('flatpak', [
  'build-bundle',
  '--runtime-repo=https://flathub.org/repo/flathub.flatpakrepo',
  repo,
  bundle,
  ID,
]);
rmSync(work, { recursive: true });
console.log(bundle);
