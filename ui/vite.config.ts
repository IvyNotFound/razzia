import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vitest/config";

process.env.TZ ??= "Europe/Paris";

export default defineConfig({
  plugins: [vue()],
  server: { port: 5183, strictPort: true },
  // One JS file, one per language and a single CSS file, with nothing inlined in the page: the CSP is strict.
  build: { target: "edge120", cssCodeSplit: false, assetsInlineLimit: 0, modulePreload: false },
  // Tests never use the network, not even for the YouTube player.
  test: { environment: "happy-dom", environmentOptions: { happyDOM: { settings: { disableIframePageLoading: true, handleDisabledFileLoadingAsSuccess: true } } }, include: ["test/**/*.test.ts"] },
});
