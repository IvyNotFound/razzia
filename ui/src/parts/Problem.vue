<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";
import { followFocus } from "../lib/focus";
import { apiErrorText } from "../lib/text";
import { app } from "../store";

const text = computed(() => app.problem && apiErrorText(app.problem));
const close = () => followFocus(() => void (app.problem = null));

// Between the title bar and the page: visible wherever the page is scrolled, and it covers nothing. The page gives up that height.
const band = ref<HTMLElement>();
const give = (height: number): void => document.documentElement.style.setProperty("--band", `${height}px`);
const watcher = new ResizeObserver(() => give(band.value?.offsetHeight ?? 0));
watch(band, (element) => {
  watcher.disconnect();
  give(element?.offsetHeight ?? 0);
  if (element) watcher.observe(element);
}, { flush: "post" });
onUnmounted(() => {
  watcher.disconnect();
  give(0);
});
</script>

<template>
  <div v-if="text" ref="band" class="problem" role="alert">
    <Icon name="alert" />
    <p><strong>{{ t("sentence", { text: text.what }) }}</strong> {{ text.todo }}</p>
    <button type="button" :aria-label="t('button.dismiss')" @click="close"><Icon name="close" /></button>
  </div>
</template>

<style scoped>
.problem {
  display: flex;
  flex: none;
  align-items: flex-start;
  gap: 0.8rem;
  padding-block: 0.7rem;
  padding-inline: var(--panel-pad) 0.9rem;
  border-bottom: 1px solid var(--edge);
  background: var(--lift);
}
.problem > .icon { margin-top: 0.17em; }
p { flex: 1; text-wrap: pretty; }
strong { font-weight: 600; }
button { display: grid; padding: 0.25rem; border: 0; border-radius: 6px; background: none; color: var(--dim); }
button:hover { background: var(--lift-2); color: var(--text); }
</style>
