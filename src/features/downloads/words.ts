import { startsLater } from '@/lib/actions';
import type { Download, Failure, FailureKind, Gate, Status, Swarm } from '@/lib/bindings';
import { moment } from '@/lib/format';
import { opening } from '@/lib/gate';

export const STATUS_WORDS: Record<Status, string> = {
  queued: 'Queued',
  connecting: 'Connecting',
  active: 'Downloading',
  paused: 'Paused',
  verifying: 'Checking',
  seeding: 'Seeding',
  completed: 'Done',
  failed: 'Failed',
};

const FAILURE_WORDS: Record<FailureKind, string> = {
  network: 'The connection was lost',
  not_found: 'The file is no longer there',
  access_denied: 'The server refused access',
  login_needed: 'The server wants a login',
  link_expired: 'The link has expired',
  changed_on_server: 'The file changed on the server',
  disk_full: 'The disk is full',
  disk: 'The file could not be written',
  checksum: 'The file arrived damaged',
  bad_link: 'The link does not work',
  server: 'The server had a problem',
  server_unknown: 'This server is new to you',
  server_changed: 'The server has a new identity',
  certificate: 'The server could not prove who it is',
  proxy_login: 'The proxy wants a login',
  duplicate: 'You already have this file',
  stream: 'This stream cannot be downloaded',
  internal: 'Something went wrong inside ZDownloadDock',
};

const ADVICE: Partial<Record<FailureKind, string>> = {
  network: 'Check your connection, then try again. What was already downloaded is kept.',
  not_found: 'The file was moved or deleted. Look for a new link.',
  access_denied: 'The link may belong to another account or may no longer be valid.',
  link_expired: 'Open the page again and copy a fresh link.',
  disk_full: 'Make some space, then try again.',
  checksum: 'Try again. If it keeps failing, the checksum or the file on the server is wrong.',
  certificate: 'The download was stopped before anything was sent.',
  proxy_login: 'Enter the user name and password under Settings, Network.',
};

export function advise(failure: Failure): string {
  if (failure.kind === 'duplicate') {
    return `Nothing was downloaded. The file is here: ${failure.detail}`;
  }
  return ADVICE[failure.kind] ?? failure.detail;
}

export function explainSwarm(swarm: Swarm): string | null {
  if (swarm.phase === 'asking') return 'Looking for the file list';
  if (swarm.phase === 'checking') return `Checking files, ${Math.floor(swarm.checked / 10_000)}%`;
  if (swarm.phase === 'downloading' && swarm.peers === 0) return 'Looking for others';
  return null;
}

export function waitsForSchedule(download: Download, gate: Gate): string | null {
  if (download.status !== 'queued' || gate.state !== 'closed' || startsLater(download)) return null;
  const until = opening(gate);
  return until ? `Waits until ${until}` : 'Waits for your schedule';
}

export function explain(download: Download): string {
  if (download.asksPlace && download.status === 'paused') return 'Where should it go?';
  if (startsLater(download) && download.startAt !== null) {
    return `Starts ${moment(download.startAt)}`;
  }
  return download.failure ? FAILURE_WORDS[download.failure.kind] : STATUS_WORDS[download.status];
}
