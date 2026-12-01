<template>
  <div class="space-y-4">
    <div>
      <label :for="id" class="block text-sm font-medium text-zinc-100">
        {{ $t("library.admin.version.installerType") }}
      </label>
      <select
        :id="id"
        v-model="kind"
        :disabled="disabled || consoleBusy"
        :aria-describedby="`${id}-help`"
        class="mt-2 block min-h-11 w-full rounded-md border-zinc-700 bg-zinc-950 py-2 text-sm text-zinc-100 focus:border-blue-500 focus:ring-blue-500 disabled:opacity-50"
      >
        <option value="Installer">{{ $t("store.view.installer") }}</option>
        <option value="Recomp">{{ $t("store.view.recomp") }}</option>
      </select>
      <p :id="`${id}-help`" class="mt-2 text-xs text-zinc-400">
        {{ $t("library.admin.version.installerTypeHelp") }}
      </p>
    </div>
    <Suspense v-if="kind === 'Recomp'">
      <ConsoleTypeSelector
        v-model="originalConsole"
        :label="$t('store.originalConsole')"
        :disabled="disabled"
        @busy="setConsoleBusy"
      />
      <template #fallback>
        <p role="status" class="text-sm text-zinc-400">
          {{ $t("library.admin.version.loadingOriginalConsoles") }}
        </p>
      </template>
    </Suspense>
  </div>
</template>

<script setup lang="ts">
import type { InstallerKind } from "~/prisma/client/enums";

defineProps<{ disabled?: boolean }>();
const kind = defineModel<InstallerKind>("kind", { required: true });
const originalConsole = defineModel<string | null>("originalConsole", {
  required: true,
});
const emit = defineEmits<{ busy: [value: boolean] }>();
const id = useId();
const consoleBusy = ref(false);

function setConsoleBusy(busy: boolean) {
  consoleBusy.value = busy;
  emit("busy", busy);
}
</script>
