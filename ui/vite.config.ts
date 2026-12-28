import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

process.env.TZ ??= "Europe/Paris";

export default defineConfig({
  plugins: [vue()],
  server: { port: 5183, strictPort: true },
  // Un fichier JS, un par langue et un seul CSS, sans rien d'écrit dans la page : la CSP est stricte.
  build: { target: "edge120", cssCodeSplit: false, assetsInlineLimit: 0, modulePreload: false },
  // Les tests ne vont jamais sur le réseau, même pour le lecteur de YouTube.
  test: { environment: "happy-dom", environmentOptions: { happyDOM: { settings: { disableIframePageLoading: true, handleDisabledFileLoadingAsSuccess: true } } }, include: ["test/**/*.test.ts"] },
});
