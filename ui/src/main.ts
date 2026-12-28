import { isTauri } from "@tauri-apps/api/core";
import { createApp } from "vue";
import { tauriApi } from "./api";
import App from "./App.vue";
import "./base.css";
import { setLanguage } from "./i18n";
import { connect } from "./store";

document.addEventListener("visibilitychange", () => document.documentElement.classList.toggle("hidden", document.hidden));

// Rien ne s'affiche avant d'avoir ses textes. Le choix de l'utilisateur arrive ensuite avec ses réglages.
await setLanguage(null);
createApp(App).mount("#app");

if (import.meta.env.DEV && !isTauri()) void import("./dev/start");
else connect(tauriApi);
