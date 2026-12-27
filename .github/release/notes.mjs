import { readFileSync } from 'node:fs';

const REPOSITORY = process.env.GITHUB_REPOSITORY ?? 'TheHolyOneZ/ZDownloadDock';
const COMMIT = process.env.GITHUB_SHA ?? 'main';
const PICTURE = `https://raw.githubusercontent.com/${REPOSITORY}/${COMMIT}/images/downloads.webp`;

const CHANGES = {
  '0.1.0': `
First release. It can do this:

- Download over HTTP, FTP and SFTP with several connections, continue after interruptions, queue, limit and schedule
- Use several networks at once, and a relay for servers that only allow one connection
- Torrents and magnet links
- Video streams (HLS and DASH) with a choice of quality
- Show the files of GitHub and Hugging Face links, with plugins for other websites
- Unpack ZIP, RAR, 7z and TAR on its own
- Sort files with rules, and undo everything
- Take over downloads from Chrome, Edge, Brave, Vivaldi, Opera, Helium and Firefox
- Be controlled with the \`zdd\` command and a local API, and send webhooks
`,
};

const FILES = `
## Which file do I need?

| System | File |
|---|---|
| Windows 10 and 11 | \`x64-setup.exe\` (\`arm64-setup.exe\` for ARM) |
| Windows without installing | \`portable.zip\` |
| Any Linux | \`.AppImage\` |
| Debian, Ubuntu, Mint | \`.deb\` |
| Fedora, openSUSE | \`.rpm\` |
| Flatpak | \`.flatpak\` |
| Only the command line | \`zdd-linux-x64.tar.gz\` or \`zdd-linux-arm64.tar.gz\` |

The browser extension comes with the app.

Windows shows a blue warning because I don't have a paid certificate to sign the files with. Click **More info**, then **Run anyway**. The checksums are in \`SHA256SUMS.txt\`.
`;

const { version } = JSON.parse(readFileSync('package.json', 'utf8'));
const changes = CHANGES[version]?.trim();
if (!changes) throw new Error(`There is no release text for ${version}`);
const isFirst = Object.keys(CHANGES).length === 1;
const intro = `ZDownloadDock is a download manager for Windows and Linux. Paste a link, and the file ends up downloaded, unpacked and in the right folder.\n\n[Website](https://zsync.eu/zdownloaddock/) · [Docs](https://zsync.eu/zdownloaddock/docs/)\n\n![The download list](${PICTURE})\n\n`;
process.stdout.write(`${isFirst ? intro : ''}${changes}\n${FILES}`);
