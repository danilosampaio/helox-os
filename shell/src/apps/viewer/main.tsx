import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

import { errorText, language, t } from "../../messages";
import { call } from "../client";

/** What a picture is, by the ending of its name: what the engine needs to be told to show it. */
export const KINDS: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  bmp: "image/bmp",
  svg: "image/svg+xml",
  ico: "image/x-icon",
};

const path = new URLSearchParams(location.search).get("path");
const name = path?.slice(path.lastIndexOf("/") + 1) ?? "";

function Viewer() {
  const [source, setSource] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [real, setReal] = useState(false);

  useEffect(() => {
    if (!path) return;
    void call("window.title", { title: name }).catch(() => undefined);
    call<{ base64: string }>("fs.bytes", { path }).then(
      ({ base64 }) => {
        const bytes = Uint8Array.from(atob(base64), (letter) => letter.charCodeAt(0));
        const kind = KINDS[name.slice(name.lastIndexOf(".") + 1).toLowerCase()] ?? "application/octet-stream";
        setSource(URL.createObjectURL(new Blob([bytes], { type: kind })));
      },
      (failure) => setError(errorText(failure)),
    );
  }, []);

  if (!path || error) return <p className="grid h-full place-items-center bg-background p-6 text-center text-sm text-muted-foreground">{error ?? t.viewer.none}</p>;
  return (
    <div className={real ? "h-full overflow-auto bg-background" : "grid h-full place-items-center overflow-hidden bg-background"}>
      {source && (
        // A click goes between the whole picture in the window and the picture at its own size.
        <img
          src={source}
          alt={name}
          title={real ? t.viewer.fit : t.viewer.real}
          className={real ? "max-w-none cursor-zoom-out" : "max-h-full max-w-full cursor-zoom-in object-contain"}
          onClick={() => setReal((now) => !now)}
          onError={() => setError(errorText({ code: "failed" }))}
        />
      )}
    </div>
  );
}

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<Viewer />);
