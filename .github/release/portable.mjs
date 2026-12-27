import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const [target, out] = process.argv.slice(2);
const folder = resolve(out, 'ZDownloadDock');
const built = join('target', target, 'release');
rmSync(folder, { recursive: true, force: true });
mkdirSync(folder, { recursive: true });
copyFileSync(join(built, 'zdownloaddock.exe'), join(folder, 'ZDownloadDock.exe'));
copyFileSync(join('src-tauri', 'binaries', `zdd-${target}.exe`), join(folder, 'zdd.exe'));
copyFileSync('LICENSE', join(folder, 'LICENSE.txt'));
writeFileSync(
  join(folder, 'portable.txt'),
  'As long as this file is here, ZDownloadDock keeps its data in the folder next to it.\r\n',
);
const name = `ZDownloadDock_${target.startsWith('aarch64') ? 'arm64' : 'x64'}-portable.zip`;
const tar = join(process.env.SystemRoot, 'System32', 'tar.exe');
const packed = spawnSync(tar, ['-a', '-c', '-f', name, 'ZDownloadDock'], { cwd: out, stdio: 'inherit' });
if (packed.status !== 0) throw new Error('The portable version could not be packed');
const start = readFileSync(join(resolve(out), name)).subarray(0, 2).toString();
if (start !== 'PK') throw new Error(`${name} is not a zip file`);
rmSync(folder, { recursive: true });
console.log(name);
