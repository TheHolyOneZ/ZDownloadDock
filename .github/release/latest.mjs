import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [folder, repository] = process.argv.slice(2);
const { version } = JSON.parse(readFileSync('package.json', 'utf8'));
const files = readdirSync(folder);
const KINDS = [
  ['windows-x86_64', /x64-setup\.exe$/],
  ['windows-aarch64', /arm64-setup\.exe$/],
  ['linux-x86_64', /amd64\.AppImage$/],
  ['linux-aarch64', /aarch64\.AppImage$/],
];

const platforms = {};
for (const [platform, ending] of KINDS) {
  const name = files.find((file) => ending.test(file));
  if (!name) continue;
  platforms[platform] = {
    signature: readFileSync(join(folder, `${name}.sig`), 'utf8').trim(),
    url: `https://github.com/${repository}/releases/download/v${version}/${encodeURIComponent(name)}`,
  };
}
if (Object.keys(platforms).length === 0) throw new Error('No signed installer was found');
const latest = { version, notes: `Version ${version}`, pub_date: new Date().toISOString(), platforms };
writeFileSync(join(folder, 'latest.json'), `${JSON.stringify(latest, null, 2)}\n`);
console.log(Object.keys(platforms).join(', '));
