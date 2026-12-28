import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

process.env.TZ ??= "Europe/Paris";

export default defineConfig({
  plugins: [vue()],
  server: { port: 5183, strictPort: true },
  // Un fichier JS, un par langue et un seul CSS, sans rien d'écrit dans la page : la CSP est stricte.
  build: { target: "edge120", cssCodeSplit: false, assetsInlineLimit: 0, modulePreload: false },
  test: { environment: "happy-dom", include: ["test/**/*.test.ts"] },
});
