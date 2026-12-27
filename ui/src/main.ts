import { isTauri } from "@tauri-apps/api/core";
import { createApp } from "vue";
import { tauriApi } from "./api";
import App from "./App.vue";
import "./base.css";
import { connect } from "./store";

createApp(App).mount("#app");

if (import.meta.env.DEV && !isTauri()) void import("./dev/start");
else connect(tauriApi);
