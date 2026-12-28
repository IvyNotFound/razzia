<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, onUnmounted, ref, watch } from "vue";
import type { Trailer } from "../contract/contract";
import { language, t } from "../i18n";
import Icon from "../lib/Icon.vue";

/** `cover` : une image du jeu, quand la bande-annonce n'a pas la sienne. */
const props = defineProps<{ trailer: Trailer; cover: string | null }>();

const YOUTUBE = "https://www.youtube-nocookie.com";
/** Sans réponse du lecteur au bout de ce délai, la vidéo est bloquée ou hors ligne. */
const SILENCE = 12_000;

/** Rien n'est créé, donc rien n'est chargé, avant le clic. */
const playing = ref(false);
const failed = ref(false);
const broken = ref(false);
const video = ref<HTMLVideoElement>();
const frame = ref<HTMLIFrameElement>();
const play = ref<HTMLButtonElement>();

// Jamais l'image de YouTube : elle préviendrait Google dès l'ouverture de la fiche.
const poster = computed(() => (props.trailer.kind === "stream" && !broken.value && props.trailer.poster) || props.cover);
const embed = computed(() => {
  if (props.trailer.kind !== "youtube") return "";
  const options = new URLSearchParams({ autoplay: "1", rel: "0", playsinline: "1", enablejsapi: "1", hl: language(), origin: location.origin });
  return `${YOUTUBE}/embed/${props.trailer.video_id}?${options}`;
});

let silence: ReturnType<typeof setTimeout> | undefined;
let greeting: ReturnType<typeof setInterval> | undefined;
function quiet(): void {
  clearTimeout(silence);
  clearInterval(greeting);
}

async function start(): Promise<void> {
  failed.value = false;
  playing.value = true;
  if (props.trailer.kind === "youtube") silence = setTimeout(fail, SILENCE);
  await nextTick();
  (video.value ?? frame.value)?.focus();
}
/** Retire le lecteur : c'est ce qui l'arrête. */
async function stop(): Promise<void> {
  if (!playing.value) return;
  const focused = document.activeElement !== null && [video.value, frame.value].includes(document.activeElement as never);
  release();
  playing.value = false;
  await nextTick();
  if (focused) play.value?.focus();
}
function fail(): void {
  if (!playing.value) return;
  failed.value = true;
  void stop();
}
/** Une vidéo détachée garderait son avance de chargement. */
function release(): void {
  quiet();
  if (!video.value) return;
  video.value.pause();
  video.value.removeAttribute("src");
  video.value.load();
}

/** Le lecteur de YouTube dit ce qui lui arrive à qui le salue, sans qu'aucun de ses scripts n'entre dans cette page. */
function greet(): void {
  clearInterval(greeting);
  const say = (message: object): void => frame.value?.contentWindow?.postMessage(JSON.stringify({ id: 1, channel: "widget", ...message }), YOUTUBE);
  greeting = setInterval(() => {
    say({ event: "listening" });
    for (const name of ["onError", "onStateChange"]) say({ event: "command", func: "addEventListener", args: [name] });
  }, 250);
}
function hear({ origin, source, data }: MessageEvent): void {
  if (origin !== YOUTUBE || !frame.value || source !== frame.value.contentWindow || typeof data !== "string") return;
  let message: { event?: unknown; info?: unknown } | null;
  try {
    message = JSON.parse(data);
  } catch {
    return;
  }
  quiet();
  if (message?.event === "onError") fail();
  // 0 : terminée. L'écran de fin proposerait d'autres vidéos.
  else if (message?.event === "onStateChange" && message.info === 0) void stop();
}
onMounted(() => addEventListener("message", hear));
onUnmounted(() => removeEventListener("message", hear));
onBeforeUnmount(release);
watch(() => props.trailer, () => {
  void stop();
  failed.value = broken.value = false;
});
defineExpose({ stop });
</script>

<template>
  <div class="film" :class="{ playing }">
    <video
      v-if="playing && trailer.kind === 'stream'"
      ref="video"
      :src="trailer.url"
      :poster="poster ?? undefined"
      :aria-label="t('trailer.title')"
      preload="none"
      autoplay
      controls
      playsinline
      tabindex="0"
      @error="fail"
      @ended="stop"
    />
    <iframe
      v-else-if="playing"
      ref="frame"
      :src="embed"
      :title="t('trailer.title')"
      sandbox="allow-scripts allow-same-origin allow-presentation"
      allow="autoplay; encrypted-media; fullscreen"
      referrerpolicy="strict-origin-when-cross-origin"
      @load="greet"
    />
    <button v-else ref="play" type="button" @click="start">
      <img v-if="poster" :src="poster" alt="" decoding="async" referrerpolicy="no-referrer" @error="broken = true" />
      <span class="disc"><Icon name="play" /></span>
      <span class="sr">{{ t("trailer.play") }}</span>
      <span v-if="trailer.kind === 'youtube'" class="small source">{{ t("trailer.youtube") }}</span>
    </button>
    <p class="small failed" role="status">{{ failed ? t("trailer.failed") : "" }}</p>
  </div>
</template>

<style scoped>
video, iframe, button { display: block; width: 100%; aspect-ratio: 16 / 9; padding: 0; overflow: hidden; border: 0; border-radius: 10px; background: var(--cover-0); }
video, iframe { background: #000; }
button { position: relative; cursor: pointer; }
img { display: block; width: 100%; height: 100%; object-fit: cover; }
.disc {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  width: clamp(2.6rem, 22%, 4.6rem);
  aspect-ratio: 1;
  margin: auto;
  border-radius: 50%;
  background: rgb(22 23 24 / 0.82);
  color: var(--text);
  font-size: clamp(1.2rem, 1.6vw, 1.8rem);
  transition: background 0.15s, color 0.15s;
}
.disc .icon { fill: currentColor; }
button:hover .disc { background: var(--accent); color: var(--on-accent); }
.source { position: absolute; inset-block-end: 0.5rem; inset-inline-start: 0.5rem; padding: 0.15rem 0.5rem; border-radius: 6px; background: rgb(22 23 24 / 0.86); color: var(--text); }
.failed:not(:empty) { margin-top: 0.5rem; }
</style>
