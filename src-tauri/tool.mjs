import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../', import.meta.url));

function run(program, args, options = {}) {
  const done = spawnSync(program, args, { cwd: ROOT, encoding: 'utf8', ...options });
  if (done.status !== 0) throw new Error(`${program} ${args.join(' ')} failed\n${done.stderr ?? ''}`);
  return done.stdout;
}

const host = /host: (\S+)/.exec(run('rustc', ['-vV']))?.[1];
const asked = process.env.ZDD_TARGET ?? process.argv[2];
const wanted = process.env.TAURI_ENV_TARGET_TRIPLE ?? asked ?? host;
const { target_directory: target } = JSON.parse(
  run('cargo', ['metadata', '--format-version', '1', '--no-deps'], { maxBuffer: 1e8 }),
);
const cross = wanted === host && !asked ? [] : ['--target', wanted];
run('cargo', ['build', '--release', '-p', 'zdd-cli', ...cross], { stdio: 'inherit' });

const ending = wanted.includes('windows') ? '.exe' : '';
const built = join(target, ...(cross.length > 0 ? [wanted] : []), 'release', `zdd${ending}`);
const folder = join(ROOT, 'src-tauri', 'binaries');
mkdirSync(folder, { recursive: true });
copyFileSync(built, join(folder, `zdd-${wanted}${ending}`));
console.log(`zdd is ready for ${wanted}`);
