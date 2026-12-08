import { Lock, LogOut, Power, RotateCcw, type LucideIcon } from "lucide-react";
import { DropdownMenu } from "radix-ui";
import { useState } from "react";

import { errorText, t } from "./messages";
import { bridge } from "./system";
import { useVeil } from "./veil";

type Deed = "logout" | "reboot" | "shutdown";
const DEEDS: { deed: Deed; Icon: LucideIcon }[] = [
  { deed: "logout", Icon: LogOut },
  { deed: "reboot", Icon: RotateCcw },
  { deed: "shutdown", Icon: Power },
];

type Props = {
  /** The request each deed is: "session." on the desktop, "greeter." on the sign-in screen. */
  prefix: "session" | "greeter";
  deeds?: readonly Deed[];
  side?: "top" | "bottom";
  /** Locks the screen, where that can be done: on the desktop. */
  onLock?: () => void;
};

/**
 * The menu for ending things: sign out, restart, shut down. Each asks to be chosen twice, since all of them
 * close what is open. The page cannot do any of it: it asks the bridge, which passes the order on.
 */
export function PowerMenu({ prefix, deeds = ["logout", "reboot", "shutdown"], side = "bottom", onLock }: Props) {
  const [armed, setArmed] = useState<Deed | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  useVeil(open, () => setOpen(false));

  const choose = (deed: Deed, event: Event) => {
    if (armed !== deed) {
      // The first choice only arms it, and keeps the menu open for the second.
      event.preventDefault();
      setArmed(deed);
      return;
    }
    bridge.call(`${prefix}.${deed}`).catch((error) => setFailure(errorText(error)));
  };

  return (
    <DropdownMenu.Root
      open={open}
      onOpenChange={(now) => {
        setOpen(now);
        setArmed(null);
        setFailure(null);
      }}
    >
      <DropdownMenu.Trigger
        aria-label={t.session.menu}
        title={failure ?? t.session.menu}
        className="grid size-6 flex-none place-items-center border border-transparent text-primary outline-none hover:border-primary/60 hover:bg-primary/15 focus-visible:border-primary focus-visible:bg-primary/15 data-[state=open]:border-primary data-[state=open]:bg-primary/15"
      >
        <Power aria-hidden className="size-3.5" />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          side={side}
          align="end"
          sideOffset={8}
          className="hud-corners z-50 min-w-52 border border-primary/40 bg-card p-1 font-mono text-xs tracking-[0.14em] text-foreground uppercase shadow-[0_0_14px_-8px_var(--primary)]"
        >
          {onLock && (
            // Closes nothing, so it is not asked twice.
            <DropdownMenu.Item onSelect={onLock} className="flex cursor-pointer items-center gap-2.5 px-2.5 py-2 outline-none data-[highlighted]:bg-primary/15">
              <Lock aria-hidden className="size-4" />
              {t.session.lock}
            </DropdownMenu.Item>
          )}
          {DEEDS.filter(({ deed }) => deeds.includes(deed)).map(({ deed, Icon }) => (
            <DropdownMenu.Item
              key={deed}
              onSelect={(event) => choose(deed, event)}
              className={
                armed === deed
                  ? "flex cursor-pointer items-center gap-2.5 bg-destructive px-2.5 py-2 text-black outline-none"
                  : "flex cursor-pointer items-center gap-2.5 px-2.5 py-2 outline-none data-[highlighted]:bg-primary/15"
              }
            >
              <Icon aria-hidden className="size-4" />
              {armed === deed ? t.session.confirm(t.session[deed]) : t.session[deed]}
            </DropdownMenu.Item>
          ))}
          {failure && (
            <p role="alert" className="px-2.5 py-2 text-destructive normal-case">
              {failure}
            </p>
          )}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}
