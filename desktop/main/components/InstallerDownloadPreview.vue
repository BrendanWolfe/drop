<template>
  <section aria-label="Installer download and disk space" class="space-y-3">
    <p
      v-if="error"
      role="alert"
      class="rounded-md bg-red-500/10 p-3 text-sm text-red-200"
    >
      Could not check the installer download: {{ error }}
      <button
        type="button"
        class="ml-1 min-h-10 underline"
        @click="$emit('retry')"
      >
        Try again
      </button>
    </p>
    <p v-else-if="!preview" role="status" class="text-sm text-zinc-400">
      Checking companion files and disk space…
    </p>
    <template v-else>
      <div
        v-if="preview.companions.length"
        class="overflow-hidden rounded-lg bg-zinc-800/70 ring-1 ring-inset ring-white/5"
      >
        <h3 class="px-3 pb-2 pt-3 text-sm font-semibold text-zinc-100">
          Companion files
        </h3>
        <ul class="max-h-40 divide-y divide-white/5 overflow-y-auto px-3">
          <li
            v-for="(item, index) in preview.companions"
            :key="index"
            class="flex justify-between gap-3 py-2 text-sm"
          >
            <div class="min-w-0">
              <p class="break-words font-medium text-zinc-100">
                {{ item.name }}
              </p>
              <p v-if="item.source" class="break-words text-xs text-zinc-400">
                {{ item.source }}
              </p>
              <p
                class="mt-0.5 text-xs"
                :class="
                  item.status.type === 'ready'
                    ? 'text-emerald-300'
                    : ['wrongVersion', 'busy'].includes(item.status.type)
                      ? 'text-amber-200'
                      : 'text-zinc-400'
                "
              >
                {{ statuses[item.status.type] }}
              </p>
            </div>
            <span class="shrink-0 tabular-nums text-zinc-300">{{
              bytes(item.size)
            }}</span>
          </li>
        </ul>
      </div>
      <div
        aria-live="polite"
        class="space-y-1 rounded-lg bg-zinc-800/70 p-3 text-xs ring-1 ring-inset ring-white/5"
      >
        <h3 class="text-sm font-semibold text-zinc-100">Disk space</h3>
        <p
          v-for="disk in preview.disks"
          :key="disk.mount"
          class="break-words tabular-nums"
          :class="
            disk.required > disk.available ? 'text-red-200' : 'text-zinc-300'
          "
        >
          <span class="font-medium">{{ disk.mount }}</span> ·
          {{ bytes(disk.required) }} needed · {{ bytes(disk.available) }} free
        </p>
        <p
          v-if="preview.disks.some((disk) => disk.required > disk.available)"
          class="pt-1 text-red-200"
        >
          Not enough disk space. Free up space or choose another location.
          <button
            type="button"
            class="ml-1 min-h-10 underline"
            @click="$emit('retry')"
          >
            Check again
          </button>
        </p>
        <p class="pt-1 text-zinc-400">
          For Drop’s downloads only. Running setup may need more space.
        </p>
      </div>
    </template>
  </section>
</template>

<script setup lang="ts">
import type { InstallerDownloadPreview } from "~/utils/installer-download-preview";

defineProps<{ preview?: InstallerDownloadPreview; error?: string }>();
defineEmits<{ retry: [] }>();

const statuses = {
  ready: "Already available · Will be reused",
  downloadNeeded: "Will download",
  missing: "Will download missing files",
  wrongVersion: "Different version installed · Not downloading",
  busy: "Source game is busy · Not downloading",
};

function bytes(size: number) {
  return size < 1000 ? `${size} B` : `${formatKilobytes(size / 1000)}B`;
}
</script>
