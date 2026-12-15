import { createMDX } from 'fumadocs-mdx/next';

const withMDX = createMDX();

/** @type {import('next').NextConfig} */
const config = {
  reactStrictMode: true,
  // Helox's package server for pkg and helox-update on installed systems (/etc/pkg.d/10_helox): pkg asks for
  // /pkg/id_ed25519.pub.toml and /pkg/x86_64-unknown-redox/FILE, and every file is on Helox's latest release
  // on GitHub, whose files are all in one place (see .github/workflows/release.yml).
  async redirects() {
    const latest = 'https://github.com/danilosampaio/helox-os/releases/latest/download';
    return [
      { source: '/pkg/x86_64-unknown-redox/:file', destination: `${latest}/:file`, permanent: false },
      { source: '/pkg/:file', destination: `${latest}/:file`, permanent: false },
    ];
  },
  async rewrites() {
    return [
      {
        source: '/docs/:path*.md',
        destination: '/llms.mdx/docs/:path*.md',
      },
      {
        source: '/docs/:path*.txt',
        destination: '/llms.mdx/docs/:path*.txt',
      },
    ];
  },
};

export default withMDX(config);
