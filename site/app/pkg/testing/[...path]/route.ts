import { gitConfig } from '@/lib/shared';

const releases = `https://github.com/${gitConfig.user}/${gitConfig.repo}/releases`;

/** The newest release, as last found: an update asks for hundreds of files, and the answer holds for a minute. */
let found: { tag: string; until: number } | undefined;

/**
 * Read from the releases' public feed and not from GitHub's API, which answers 60 questions an hour to an
 * address without an account, and these machines share theirs with everyone's: a release could be hours old
 * and still not be told of. A release's name is its day and time, so the newest is the last by name. Its tag is
 * there from the start of its build, and is passed over until its files are.
 */
async function newest(): Promise<string | undefined> {
  if (found && Date.now() < found.until) return found.tag;
  const feed = await fetch(`${releases}.atom`, { cache: 'no-store' });
  if (!feed.ok) return found?.tag;
  const tags = [...(await feed.text()).matchAll(/<id>[^<]*\/(v\d{4}\.\d\d\.\d\d-\d{4})<\/id>/g)].map((entry) => entry[1]);
  for (const tag of tags.sort().reverse()) {
    const there = await fetch(`${releases}/download/${tag}/helox-release.toml`, { method: 'HEAD', cache: 'no-store' });
    if (there.ok) {
      found = { tag, until: Date.now() + 60_000 };
      return tag;
    }
  }
  return found?.tag;
}

/**
 * Helox's testing channel: the files of the newest release, pre-releases included (a release is one until
 * it is promoted), for installed systems switched to it (helox-update channel testing). The stable channel,
 * /pkg, is a plain redirect to the latest release (next.config.mjs). pkg asks for /id_ed25519.pub.toml and
 * /x86_64-unknown-redox/FILE; every file of a release is in one place.
 */
export async function GET(_request: Request, { params }: { params: Promise<{ path: string[] }> }) {
  const { path } = await params;
  const file = path.at(-1) ?? '';
  if (!/^[A-Za-z0-9._+-]+$/.test(file)) return new Response('no such file', { status: 404 });
  const tag = await newest();
  if (!tag) return new Response('the releases could not be read', { status: 502 });
  return Response.redirect(`${releases}/download/${tag}/${file}`, 307);
}
