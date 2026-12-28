<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import Icon from "../lib/Icon.vue";
import { followFocus } from "../lib/focus";
import { apiErrorText } from "../lib/text";
import { app } from "../store";

const text = computed(() => app.problem && apiErrorText(app.problem));
const close = () => followFocus(() => void (app.problem = null));
</script>

<template>
  <div v-if="text" class="problem" role="alert">
    <Icon name="alert" />
    <p><strong>{{ t("sentence", { text: text.what }) }}</strong> {{ text.todo }}</p>
    <button type="button" :aria-label="t('button.dismiss')" @click="close"><Icon name="close" /></button>
  </div>
</template>

<style scoped>
.problem {
  position: sticky;
  top: 1rem;
  z-index: 1;
  display: flex;
  align-items: flex-start;
  gap: 0.8rem;
  max-width: 48rem;
  padding-block: 0.8rem;
  padding-inline: 1.1rem 0.9rem;
  border: 1px solid var(--edge);
  border-radius: 10px;
  background: var(--bg);
}
.problem > .icon { margin-top: 0.17em; }
p { flex: 1; text-wrap: pretty; }
strong { font-weight: 600; }
button { display: grid; padding: 0.25rem; border: 0; border-radius: 6px; background: none; color: var(--dim); }
button:hover { background: var(--lift); color: var(--text); }
</style>
