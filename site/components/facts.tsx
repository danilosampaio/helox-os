import type { ReactNode } from 'react';

/** The head of a page about one fix: which part of Redox, our patch (or `instead`, when Redox has the change itself now), and the test that guards it. */
export function Facts({ part, patch, instead, test }: { part: ReactNode; patch?: string; instead?: ReactNode; test: ReactNode }) {
  const rows: [string, ReactNode][] = [
    ['Part of Redox', part],
    ['Our change', instead ?? <a key="patch" href={`https://github.com/danilosampaio/helox-os/blob/main/recipe/${patch}`}><code>recipe/{patch}</code></a>],
    ['Test', test],
  ];
  return (
    <dl className="not-prose my-6 grid grid-cols-[max-content_1fr] overflow-hidden rounded-xl border text-sm">
      {rows.map(([name, value]) => (
        <div key={name} className="col-span-2 grid grid-cols-subgrid border-b last:border-b-0">
          <dt className="bg-fd-muted/50 px-4 py-2.5 font-medium">{name}</dt>
          <dd className="px-4 py-2.5 [&_a]:underline [&_a]:underline-offset-4 [&_code]:font-mono [&_code]:text-[0.8125rem]">{value}</dd>
        </div>
      ))}
    </dl>
  );
}
