import { Check, ChevronDown } from "lucide-react";
import { Select as Radix } from "radix-ui";

type Props = { label: string; value: string; options: [key: string, text: string][]; onChange: (value: string) => void };

/**
 * A list to pick one of, drawn by the page itself. The engine's own, for a `select`, is a window apart:
 * on Redox it comes with a title bar, out of place, and takes the keyboard from the desktop.
 */
export function Select({ label, value, options, onChange }: Props) {
  return (
    <Radix.Root value={value} onValueChange={onChange}>
      <Radix.Trigger aria-label={label} className="flex h-8 min-w-0 flex-1 items-center justify-between gap-2 rounded-md border bg-background px-2 text-left outline-none focus-visible:border-ring data-[state=open]:border-ring">
        <span className="truncate">
          <Radix.Value />
        </span>
        <Radix.Icon>
          <ChevronDown className="size-4 opacity-60" />
        </Radix.Icon>
      </Radix.Trigger>
      <Radix.Portal>
        <Radix.Content
          position="popper"
          sideOffset={4}
          className="z-50 max-h-[min(16rem,var(--radix-select-content-available-height))] min-w-[var(--radix-select-trigger-width)] overflow-hidden rounded-md border border-primary/40 bg-card text-sm text-foreground shadow-[0_0_18px_-6px_var(--primary)]"
        >
          <Radix.Viewport className="p-1">
            {options.map(([key, text]) => (
              <Radix.Item key={key} value={key} className="relative flex cursor-default items-center rounded-sm py-1.5 pr-8 pl-2 outline-none select-none data-[highlighted]:bg-primary/15">
                <Radix.ItemText>{text}</Radix.ItemText>
                <Radix.ItemIndicator className="absolute right-2">
                  <Check className="size-4 text-primary" />
                </Radix.ItemIndicator>
              </Radix.Item>
            ))}
          </Radix.Viewport>
        </Radix.Content>
      </Radix.Portal>
    </Radix.Root>
  );
}
