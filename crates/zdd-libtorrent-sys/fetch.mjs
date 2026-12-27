import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, createWriteStream, existsSync, mkdirSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const TARGET = resolve(process.argv[2] ?? process.env.ZDD_NATIVE ?? join(HERE, '..', '..', 'native'));

const PARTS = [
  {
    name: 'libtorrent',
    url: 'https://github.com/arvidn/libtorrent/releases/download/v2.1.3/libtorrent-rasterbar-2.1.3.tar.gz',
    sha256: 'de05681acc564651211b4351af7d633a7a225587f0604611d657729dec299ae6',
    only: [],
  },
  {
    name: 'boost',
    url: 'https://archives.boost.io/release/1.92.0/source/boost_1_92_0.tar.gz',
    sha256: 'c4a3b310ddd2472416e091067166b0713be97c63f38c212c484ada022fd296ce',
    only: ['boost_1_92_0/boost'],
  },
];

async function hashOf(path) {
  const hash = createHash('sha256');
  await pipeline(createReadStream(path), hash);
  return hash.digest('hex');
}

async function fetchPart({ name, url, sha256, only }) {
  const folder = join(TARGET, name);
  if (existsSync(folder)) {
    console.log(`${name}: already there`);
    return;
  }
  const archive = join(TARGET, `${name}.tar.gz`);
  const response = await fetch(url);
  if (!response.ok || !response.body) throw new Error(`${url} answered ${response.status}`);
  await pipeline(Readable.fromWeb(response.body), createWriteStream(archive));
  const found = await hashOf(archive);
  if (found !== sha256) {
    rmSync(archive);
    throw new Error(`${name}: the checksum is ${found}, expected ${sha256}`);
  }
  mkdirSync(folder);
  const unpacked = spawnSync('tar', ['-xzf', archive, '-C', folder, '--strip-components=1', ...only], {
    stdio: 'inherit',
  });
  rmSync(archive);
  if (unpacked.status !== 0) {
    rmSync(folder, { recursive: true });
    throw new Error(`${name}: could not be unpacked`);
  }
  console.log(`${name}: ready in ${folder}`);
}

mkdirSync(TARGET, { recursive: true });
await Promise.all(PARTS.map(fetchPart));
