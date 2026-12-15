'use client';

import { Check, Copy } from 'lucide-react';
import { type ReactNode, useState } from 'react';

/** A shell command, on as many lines as it is given on, with a button that copies it; `children` is the same, in colours. */
export function CopyCommand({ command, children }: { command: string; children?: ReactNode }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="flex items-start gap-2 rounded-lg border bg-fd-card px-4 py-3 font-mono text-[13px] leading-6">
      <span className="select-none text-fd-muted-foreground">$</span>
      <div className="shiki min-w-0 flex-1 whitespace-pre-wrap [overflow-wrap:anywhere] [&_.line]:p-0!">{children ?? <code>{command}</code>}</div>
      <button
        type="button"
        aria-label="Copy the command"
        className="rounded-md p-1.5 text-fd-muted-foreground transition-colors hover:bg-fd-accent hover:text-fd-foreground"
        onClick={() => {
          void navigator.clipboard.writeText(command);
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        }}
      >
        {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
      </button>
    </div>
  );
}
