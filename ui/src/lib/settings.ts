import { ref, toRaw, watch } from "vue";
import type { AppSnapshot, Settings } from "../contract/contract";
import { saveSettings } from "../store";
import { modeOf } from "./text";

function copy(settings: Settings): Settings {
  const clone = structuredClone(toRaw(settings));
  clone.modes.steam = modeOf(clone, "steam");
  return clone;
}

/** Brouillon des réglages : chaque changement est enregistré aussitôt, l'un après l'autre. */
export function useSettings(snapshot: () => AppSnapshot) {
  const draft = ref(copy(snapshot().settings));
  const outcome = ref<"" | "saved" | "refused">("");
  let waiting = 0;
  let queue: Promise<unknown> = Promise.resolve();

  // Un état reçu pendant l'enregistrement ne doit pas annuler un choix plus récent.
  watch(
    () => snapshot().settings,
    (settings) => {
      if (waiting === 0) draft.value = copy(settings);
    },
  );

  function save(): Promise<boolean> {
    const wanted = structuredClone(toRaw(draft.value));
    waiting++;
    outcome.value = "";
    const done = queue.then(async () => {
      const ok = await saveSettings(wanted);
      waiting--;
      if (!ok) draft.value = copy(snapshot().settings);
      if (waiting === 0) outcome.value = ok ? "saved" : "refused";
      return ok;
    });
    queue = done;
    return done;
  }
  return { draft, outcome, save };
}
