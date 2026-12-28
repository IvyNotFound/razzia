<script setup lang="ts">
import { reactive, watch } from "vue";
import type { ApiError } from "../contract/contract";
import { LANGUAGES } from "../i18n/list";
import { connect } from "../store";
import { fakeApi, FIXTURES, type Options } from "./fake";

/** `?s=active&dry&covers=tall&mode=steam:auto&account=epic:busy&fail=busy&load=wait&history=storage&bare` */
const url = new URLSearchParams(location.search);
const pairs = (name: string) => Object.fromEntries((url.get(name) ?? "").split(",").filter(Boolean).map((p) => p.split(":")));
const pick = reactive({
  scenario: url.get("s") ?? "active",
  dry: url.has("dry"),
  covers: url.get("covers") ?? "",
  language: url.get("language") ?? "",
  fail: url.get("fail") ?? "",
  load: url.get("load") ?? "",
  history: url.get("history") ?? "",
  sheet: url.get("sheet") ?? "",
});
const ERRORS: ApiError[] = ["offline", "busy", "unknown_offer", "invalid_settings", "closed_by_user", "login_refused", "store_changed", "claim_pending", "update_refused", "storage", "internal"];

let stop = (): void => {};
watch(
  pick,
  () => {
    stop();
    stop = connect(
      fakeApi(pick.scenario, {
        dry: pick.dry,
        language: pick.language || undefined,
        covers: (pick.covers || undefined) as Options["covers"],
        fail: (pick.fail || undefined) as Options["fail"],
        load: (pick.load || undefined) as Options["load"],
        history: (pick.history || undefined) as Options["history"],
        sheet: (pick.sheet || undefined) as Options["sheet"],
        mode: pairs("mode"),
        account: pairs("account"),
        delay: 1500,
      }),
    );
  },
  { immediate: true },
);
const bare = url.has("bare");
</script>

<template>
  <details v-if="!bare" class="dev">
    <summary>État fictif : {{ pick.scenario }}</summary>
    <label>Scénario <select v-model="pick.scenario"><option v-for="(_, name) in FIXTURES" :key="name">{{ name }}</option></select></label>
    <label>Simulation <input v-model="pick.dry" type="checkbox" /></label>
    <label>Jaquettes
      <select v-model="pick.covers"><option value="">absentes</option><option value="tall">en hauteur</option><option value="wide">en largeur</option><option value="broken">cassées</option></select>
    </label>
    <label>Langue <select v-model="pick.language"><option value="">navigateur</option><option v-for="(_, tag) in LANGUAGES" :key="tag">{{ tag }}</option></select></label>
    <label>Commandes <select v-model="pick.fail"><option value="">réussies</option><option v-for="e in ERRORS" :key="e">{{ e }}</option></select></label>
    <label>Chargement <select v-model="pick.load"><option value="">réussi</option><option>wait</option><option v-for="e in ERRORS" :key="e">{{ e }}</option></select></label>
    <label>Historique <select v-model="pick.history"><option value="">réussi</option><option>wait</option><option v-for="e in ERRORS" :key="e">{{ e }}</option></select></label>
    <label>Fiche <select v-model="pick.sheet"><option value="">complète</option><option>wait</option><option>partial</option><option>empty</option><option>foreign</option><option>long</option><option>arabic</option><option>no_shots</option><option v-for="e in ERRORS" :key="e">{{ e }}</option></select></label>
  </details>
</template>

<style scoped>
.dev { position: fixed; right: 12px; bottom: 12px; z-index: 10; padding: 8px 12px; border: 1px dashed #888; border-radius: 6px; background: #000; color: #ddd; font: 12px/1.6 "Segoe UI", sans-serif; }
label { display: flex; justify-content: space-between; gap: 12px; margin-top: 6px; }
select { background: #222; border: 1px solid #555; border-radius: 3px; }
</style>
