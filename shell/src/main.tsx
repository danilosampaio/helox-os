import { createRoot } from "react-dom/client";

import { App } from "./App";
import { language } from "./messages";

document.documentElement.lang = language === "pt" ? "pt-BR" : "en";
createRoot(document.getElementById("root")!).render(<App />);
