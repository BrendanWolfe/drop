<template>
  <ModalTemplate
    :model-value="true"
    @update:model-value="if (!$event && !busy) emit('close');"
  >
    <template #default>
      <DialogTitle class="font-display text-lg font-semibold text-zinc-100">
        {{ confirming ? "Remove from library?" : "Manage library" }}
      </DialogTitle>
      <p class="break-words text-sm text-zinc-300">{{ game.mName }}</p>
      <template v-if="confirming">
        <p class="text-sm text-zinc-400">
          This removes the game from your main library. Downloaded files and
          custom collections are kept.
        </p>
      </template>
      <template v-else>
        <div
          class="flex flex-wrap items-center justify-between gap-x-4 rounded-lg bg-zinc-900 p-2 pl-3"
        >
          <span class="text-sm font-medium text-zinc-200">{{
            inLibrary ? "In your library" : "Not in your library"
          }}</span>
          <button
            type="button"
            class="action"
            :disabled="busy || !snapshot"
            @click="inLibrary ? askToRemove() : change(null, true)"
          >
            {{ inLibrary ? "Remove from library…" : "Add to library" }}
          </button>
        </div>
        <fieldset :disabled="busy || !snapshot" class="space-y-1">
          <legend class="mb-1 text-sm font-semibold text-zinc-200">
            Collections
          </legend>
          <p v-if="!snapshot" class="text-sm text-zinc-400">
            Loading your library…
          </p>
          <p v-else-if="!collections.length" class="text-sm text-zinc-400">
            You don’t have any custom collections yet.
          </p>
          <div v-else class="max-h-56 overflow-y-auto">
            <label
              v-for="collection in collections"
              :key="collection.id"
              class="flex min-h-10 cursor-pointer items-center gap-3 rounded-md px-2 text-sm text-zinc-200 hover:bg-zinc-700/60"
            >
              <input
                type="checkbox"
                :checked="includesGame(collection.id, collection.entries)"
                class="size-4 shrink-0 rounded border-zinc-500 bg-zinc-900 text-blue-500 focus:ring-blue-400 disabled:opacity-50"
                @change="
                  toggleCollection(collection.id, collection.entries, $event)
                "
              />
              <span class="min-w-0 break-words">{{ collection.name }}</span>
            </label>
          </div>
        </fieldset>
      </template>
      <p v-if="error" role="alert" class="text-sm text-red-300">{{ error }}</p>
      <p v-if="notice" role="status" class="text-sm text-emerald-300">
        {{ notice }}
      </p>
    </template>
    <template #buttons>
      <button
        v-if="confirming"
        type="button"
        :disabled="busy || !inLibrary"
        class="action bg-red-700 hover:bg-red-600"
        @click="change(null, false)"
      >
        {{ busy ? "Removing…" : "Remove from library" }}
      </button>
      <button
        type="button"
        :disabled="busy"
        class="action"
        @click="emit('close')"
      >
        {{ confirming ? "Cancel" : "Done" }}
      </button>
    </template>
  </ModalTemplate>
</template>

<script setup lang="ts">
import { DialogTitle } from "@headlessui/vue";
import { invoke } from "@tauri-apps/api/core";
import { useLibraryContext } from "~/composables/library-context";
import type { Collection, Game } from "~/types";

const props = defineProps<{ game: Game; confirmRemoval: boolean }>();
const emit = defineEmits<{ close: [] }>();
const { snapshot } = useLibraryContext();
const confirming = ref(props.confirmRemoval);
const busy = ref(false);
const error = ref("");
const notice = ref("");
const membership = ref(new Map<string | null, boolean>());
const inLibrary = computed(
  () =>
    membership.value.get(null) ??
    !!snapshot.value?.library.some(({ id }) => id === props.game.id),
);
const collections = computed(
  () =>
    snapshot.value?.collections.filter((collection) => !collection.isDefault) ??
    [],
);

function includesGame(collectionId: string, entries: Collection["entries"]) {
  return (
    membership.value.get(collectionId) ??
    entries.some(({ gameId }) => gameId === props.game.id)
  );
}

function toggleCollection(
  collectionId: string,
  entries: Collection["entries"],
  event: Event,
) {
  const checkbox = event.currentTarget as HTMLInputElement;
  const included = checkbox.checked;
  // Only show a saved membership after the server accepts it.
  checkbox.checked = includesGame(collectionId, entries);
  void change(collectionId, included);
}

function askToRemove() {
  error.value = "";
  notice.value = "";
  confirming.value = true;
}

async function change(collectionId: string | null, included: boolean) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  notice.value = "";
  try {
    await invoke("set_library_membership", {
      gameId: props.game.id,
      collectionId,
      included,
    });
    membership.value.set(collectionId, included);
    if (confirming.value && !included) emit("close");
    else
      notice.value = collectionId
        ? "Collection updated."
        : "Added to your library.";
  } catch (cause) {
    error.value = String(cause);
  } finally {
    busy.value = false;
  }
}
</script>

<style scoped>
.action {
  @apply min-h-10 rounded-md px-3 py-2 text-sm font-semibold text-zinc-100 hover:bg-zinc-700 focus-visible:outline focus-visible:outline-2 focus-visible:outline-blue-400 disabled:opacity-50;
}
</style>
