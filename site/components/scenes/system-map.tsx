import { source } from '@/lib/source';
import { type Changes, SystemMapView } from './system-map-view';

/** Which part of the map a page of /docs/fixes or /docs/improvements is about, by its folder and its name. */
const about: [RegExp, string][] = [
  [/^kernel\//, 'kernel'],
  [/^relibc\//, 'relibc'],
  [/^orbital\//, 'orbital'],
  [/^redoxfs\//, 'redoxfs'],
  [/^gtk3\//, 'view'],
  [/^base\/(netstack|dhcpd)/, 'netstack'],
  [/^base\/(wired|rtl8125|wifi)/, 'cards'],
  [/^base\/ihdad/, 'sound'],
  [/^base\/storage/, 'disks'],
  [/^base\/(xhcid|usb)/, 'usb'],
  [/^base\/inputd/, 'inputd'],
];

/** The map of the system, with what Helox changed in each part taken from the pages that tell it. */
export function SystemMap() {
  const changes: Record<string, Changes> = {};
  for (const page of source.getPages()) {
    const [kind, ...rest] = page.slugs;
    if ((kind !== 'fixes' && kind !== 'improvements') || rest.length < 2) continue;
    const part = about.find(([pattern]) => pattern.test(rest.join('/')))?.[1];
    if (!part) continue;
    changes[part] ??= { fixes: [], improvements: [] };
    changes[part][kind].push({ title: page.data.title, url: page.url });
  }
  return <SystemMapView changes={changes} />;
}
