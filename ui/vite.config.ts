import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [vue()],
  server: { port: 5183, strictPort: true },
  build: { target: "edge120", cssCodeSplit: false },
});
