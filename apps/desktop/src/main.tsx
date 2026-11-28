import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles/globals.css";
import App from "./App";
import { EngineProvider } from "./lib/store";
import { initTheme } from "./lib/theme";
import { setLocale } from "./lib/i18n";

initTheme();
setLocale(null);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <EngineProvider>
      <App />
    </EngineProvider>
  </StrictMode>,
);
