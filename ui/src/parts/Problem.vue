<script setup lang="ts">
import { computed } from "vue";
import Icon from "../lib/Icon.vue";
import { apiErrorText } from "../lib/text";
import { app } from "../store";

const text = computed(() => app.problem && apiErrorText(app.problem));
</script>

<template>
  <div v-if="text" class="problem" role="alert">
    <Icon name="alert" />
    <p><strong>{{ text.what }}.</strong> {{ text.todo }}</p>
    <button type="button" aria-label="Fermer ce message" @click="app.problem = null"><Icon name="close" /></button>
  </div>
</template>

<style scoped>
.problem {
  display: flex;
  align-items: flex-start;
  gap: 0.8rem;
  max-width: 48rem;
  padding: 0.8rem 0.9rem 0.8rem 1.1rem;
  border: 1px solid var(--edge);
  border-radius: 10px;
}
.problem > .icon { margin-top: 0.17em; }
p { flex: 1; text-wrap: pretty; }
strong { font-weight: 600; }
button { display: grid; padding: 0.25rem; border: 0; border-radius: 6px; background: none; color: var(--dim); }
button:hover { background: var(--lift); color: var(--text); }
</style>
