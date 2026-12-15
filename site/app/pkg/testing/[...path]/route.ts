import { gitConfig } from '@/lib/shared';

const repo = `${gitConfig.user}/${gitConfig.repo}`;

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
  const answer = await fetch(`https://api.github.com/repos/${repo}/releases?per_page=20`, {
    headers: { Accept: 'application/vnd.github+json' },
    next: { revalidate: 60 },
  });
  if (!answer.ok) return new Response('the releases could not be read', { status: 502 });
  const releases: { tag_name: string; draft: boolean; published_at: string }[] = await answer.json();
  // GitHub's list does not begin with the newest: the latest (promoted) release may come before it.
  const [newest] = releases
    .filter((release) => !release.draft && release.tag_name.startsWith('v'))
    .sort((a, b) => b.published_at.localeCompare(a.published_at));
  if (!newest) return new Response('no release yet', { status: 404 });
  return Response.redirect(`https://github.com/${repo}/releases/download/${newest.tag_name}/${file}`, 307);
}
