<template>
  <span
    class="grid shrink-0 place-items-center overflow-hidden rounded-lg bg-zinc-800 outline outline-white/10 -outline-offset-1"
    aria-hidden="true"
  >
    <img
      v-if="objectId && !failed"
      :src="useObject(objectId)"
      class="size-full object-cover"
      alt=""
      loading="lazy"
      @error="failed = true"
    />
    <PuzzlePieceIcon v-else class="size-5 text-zinc-500" />
  </span>
</template>

<script setup lang="ts">
import { PuzzlePieceIcon } from "@heroicons/vue/24/outline";

const props = defineProps<{ objectId: string }>();
const failed = ref(false);
watch(
  () => props.objectId,
  () => (failed.value = false),
);
</script>
