# Helox OS documentation site

The documentation and, later, the landing page of Helox OS: Next.js with [Fumadocs](https://fumadocs.dev),
in the look of [shadcn/ui](https://ui.shadcn.com) (its neutral theme, Geist). Pages are MDX in
`content/docs/`; the diagrams that play step by step are `components/sequence.tsx`, and the head of each
page about a change to Redox is `components/facts.tsx`.

```bash
npm install
npm run dev      # http://localhost:3000/docs
npm run build    # what Vercel runs
```

On Vercel the project's root directory is `site/`.
