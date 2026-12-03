// The web browser's pages. A site is not shown by the desktop's page but by the window program, which lays
// a view of its own over the desktop at the place it is told (see webdesk-view.c). This is what tells it.

export type SiteState = { id: number; title: string; url: string; loading: boolean; back: boolean; forward: boolean };
export type Box = { x: number; y: number; width: number; height: number };

/** Whether the window program is there to show sites: not in an ordinary browser, where a frame stands in. */
export const sitesByWindow = () => document.documentElement.dataset.webdeskSites === "window";

const watchers = new Map<number, (state: SiteState) => void>();
(window as unknown as { __webdeskSite: (state: SiteState) => void }).__webdeskSite = (state) => watchers.get(state.id)?.(state);

function tell(...fields: (string | number)[]) {
  // Left in an attribute of the document for the window program's script to take, as requests to the bridge are.
  document.documentElement.setAttribute("data-webdesk-site", fields.join("\t"));
  dispatchEvent(new Event("webdesk-site"));
}

const whole = (box: Box) => [box.x, box.y, box.width, box.height].map(Math.round);

export const sites = {
  open(id: number, box: Box, url: string, watch: (state: SiteState) => void) {
    watchers.set(id, watch);
    tell("open", id, ...whole(box), url);
  },
  place: (id: number, box: Box) => tell("place", id, ...whole(box)),
  show: (id: number, shown: boolean) => tell("show", id, shown ? 1 : 0),
  go: (id: number, url: string) => tell("go", id, url),
  back: (id: number) => tell("back", id),
  forward: (id: number) => tell("forward", id),
  reload: (id: number) => tell("reload", id),
  stop: (id: number) => tell("stop", id),
  close(id: number) {
    watchers.delete(id);
    tell("close", id);
  },
  /** A picture of the whole screen, kept under this name in the Pictures folder; `__webdeskShot` is told where. */
  shot: (name: string) => tell("shot", 0, name),
};
