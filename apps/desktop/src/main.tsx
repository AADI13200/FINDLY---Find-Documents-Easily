import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/globals.css";
import App from "./App";
import { EngineProvider } from "./lib/store";
import { initTheme } from "./lib/theme";
import { setLocale } from "./lib/i18n";
import { isAndroid } from "./lib/api";

initTheme();
setLocale(null);
if (isAndroid) document.documentElement.classList.add("android");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <EngineProvider>
      <App />
    </EngineProvider>
  </StrictMode>,
);
