import { ref, toRaw, watch } from "vue";
import type { AppSnapshot, Settings } from "../contract/contract";
import { saveSettings } from "../store";

const copy = (settings: Settings): Settings => structuredClone(toRaw(settings));

/** Settings draft: each change is saved at once, one after the other. */
export function useSettings(snapshot: () => AppSnapshot) {
  const draft = ref(copy(snapshot().settings));
  const outcome = ref<"" | "saved" | "refused">("");
  let waiting = 0;
  let queue: Promise<unknown> = Promise.resolve();

  // A state received while saving must not undo a more recent choice.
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
