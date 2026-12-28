<script setup lang="ts">
import { onMounted } from "vue";
import { t } from "../i18n";
import { markConsentShown } from "../lib/consent";

onMounted(markConsentShown);
</script>

<template>
  <p id="epic-consent" class="dim">{{ t("epic.consent", { notify: t("mode.notify") }) }}</p>
</template>
