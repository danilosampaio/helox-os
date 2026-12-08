import { createRoot } from "react-dom/client";

import { App } from "./App";
import { language } from "./messages";
import { wallReady } from "./wall";

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
void wallReady().then(() => createRoot(document.getElementById("root")!).render(<App />));
