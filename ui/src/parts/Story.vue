<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { t } from "../i18n";
import { readStory } from "../lib/story";

/** Description from a store: always shown as is, never read as HTML. */
const props = defineProps<{ text: string; language: string | null }>();
const blocks = computed(() => readStory(props.text));

// Beyond about fifteen lines, the rest waits for a click. Not for two more lines.
const LINES = 15;
const SLACK = 3;
const body = ref<HTMLElement>();
const long = ref(false);
const open = ref(false);
function measure(): void {
  if (!body.value) return;
  const line = parseFloat(getComputedStyle(body.value).lineHeight);
  long.value = body.value.scrollHeight > line * (LINES + SLACK);
}
let watcher: ResizeObserver | undefined;
onMounted(() => {
  measure();
  watcher = new ResizeObserver(measure);
  if (body.value) watcher.observe(body.value);
});
onUnmounted(() => watcher?.disconnect());

function toggle(): void {
  open.value = !open.value;
  // Folded from the bottom of the text: go back to its start.
  if (!open.value && (body.value?.getBoundingClientRect().top ?? 0) < 0) body.value?.scrollIntoView({ block: "start" });
}
</script>

<template>
  <div>
    <div id="story" ref="body" class="story" :class="{ folded: long && !open }" :style="{ '--lines': LINES }" :lang="language ?? undefined">
      <template v-for="(block, i) in blocks" :key="i">
        <h3 v-if="block.kind === 'heading'" dir="auto">{{ block.text }}</h3>
        <ul v-else-if="block.kind === 'list'" dir="auto">
          <li v-for="(item, j) in block.items" :key="j">{{ item }}</li>
        </ul>
        <p v-else dir="auto">{{ block.text }}</p>
      </template>
    </div>
    <button v-if="long" class="quiet more" type="button" aria-controls="story" :aria-expanded="open" @click="toggle">
      {{ t(open ? "game.less" : "game.more") }}
    </button>
  </div>
</template>

<style scoped>
.story { scroll-margin-top: 4rem; font-size: 1.05rem; line-height: 1.6; overflow-wrap: break-word; }
.folded { max-height: calc(var(--lines) * 1.6em); overflow: hidden; mask-image: linear-gradient(#000 calc(100% - 5em), transparent); }
p { white-space: pre-line; text-wrap: pretty; }
p, ul { margin-top: 0.9em; }
h3 { margin-top: 1.7em; font-weight: 650; line-height: 1.35; text-wrap: balance; }
h3 + p, h3 + ul { margin-top: 0.45em; }
.story > :first-child { margin-top: 0; }
ul { padding-inline-start: 1.25em; list-style: disc; }
li { padding-inline-start: 0.2em; }
li + li { margin-top: 0.35em; }
li::marker { color: var(--dim); }
.more { margin-top: 0.9rem; }
</style>
