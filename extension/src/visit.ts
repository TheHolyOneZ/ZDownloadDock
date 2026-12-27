import type { Header } from './bridge';
import { LOGIN_NEEDS, type Options } from './options';

const UNSAFE = /[^\t\x20-\x7e]/;

export async function headersFor(
  link: string,
  page: string | undefined,
  options: Options,
): Promise<Header[]> {
  const headers: Header[] = [{ name: 'User-Agent', value: navigator.userAgent }];
  if (page && /^https?:/i.test(page)) {
    headers.push({ name: 'Referer', value: page.split('#')[0] ?? page });
  }
  if (options.login && /^https?:/i.test(link) && (await chrome.permissions.contains(LOGIN_NEEDS))) {
    const cookies = await chrome.cookies.getAll({ url: link });
    const value = cookies.map((cookie) => `${cookie.name}=${cookie.value}`).join('; ');
    if (value) headers.push({ name: 'Cookie', value });
  }
  return headers.filter(({ value }) => value.length < 8000 && !UNSAFE.test(value));
}
