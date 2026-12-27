<script setup lang="ts">
import { onMounted } from "vue";
import { markConsentShown } from "../lib/consent";
import { EPIC_CONSENT } from "../lib/text";

onMounted(markConsentShown);
</script>

<template>
  <p id="epic-consent" class="dim">{{ EPIC_CONSENT }}</p>
</template>
