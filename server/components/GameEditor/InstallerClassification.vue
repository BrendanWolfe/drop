<template>
  <ModalTemplate v-model="open">
    <DialogTitle class="text-base font-semibold text-zinc-100">
      {{ $t("library.admin.version.editInstallerType") }}
    </DialogTitle>
    <InstallerClassificationFields
      v-model:kind="kind"
      v-model:original-console="originalConsole"
      :disabled="saving"
      @busy="consoleBusy = $event"
    />
    <p v-if="error" role="alert" class="text-sm text-red-300">{{ error }}</p>
    <template #buttons>
      <LoadingButton
        :disabled="saving || consoleBusy || !dirty"
        :loading="saving"
        @click="save"
      >
        {{ $t("library.admin.version.saveInstallerType") }}
      </LoadingButton>
      <button
        type="button"
        :disabled="saving || consoleBusy"
        class="min-h-11 rounded-md bg-zinc-800 px-3 text-sm font-semibold text-zinc-100 hover:bg-zinc-700 focus-visible:outline-2 focus-visible:outline-blue-400 disabled:opacity-50"
        @click="open = false"
      >
        {{ $t("cancel") }}
      </button>
    </template>
  </ModalTemplate>
</template>

<script setup lang="ts">
import { DialogTitle } from "@headlessui/vue";
import type { SerializeObject } from "nitropack";
import { FetchError } from "ofetch";
import type { AdminFetchGameType } from "~/server/api/v1/admin/game/[id]/index.get";

type Version = SerializeObject<AdminFetchGameType>["versions"][number];
type Classification = Pick<
  Version,
  "installerKind" | "recompConsoleTypeId" | "recompConsoleType"
>;
const props = defineProps<{ gameId: string; version: Version }>();
const emit = defineEmits<{ saved: [value: Classification] }>();
const open = defineModel<boolean>({ required: true });
const { t } = useI18n();
const kind = ref(props.version.installerKind);
const originalConsole = ref(props.version.recompConsoleTypeId);
const consoleBusy = ref(false);
const saving = ref(false);
const error = ref("");
const consoleToSave = computed(() =>
  kind.value === "Recomp" ? originalConsole.value : null,
);
const dirty = computed(
  () =>
    kind.value !== props.version.installerKind ||
    consoleToSave.value !== props.version.recompConsoleTypeId,
);

async function save() {
  if (saving.value || consoleBusy.value || !dirty.value) return;
  saving.value = true;
  error.value = "";
  try {
    const classification = await $dropFetch(
      "/api/v1/admin/game/:id/versions/:versionid/installer-classification",
      {
        method: "PATCH",
        params: { id: props.gameId, versionid: props.version.versionId },
        body: {
          installerKind: kind.value,
          recompConsoleTypeId: consoleToSave.value,
        },
      },
    );
    emit("saved", classification);
    open.value = false;
  } catch (cause) {
    error.value =
      (cause instanceof FetchError && cause.data?.message) ||
      t("library.admin.version.installerTypeError");
  } finally {
    saving.value = false;
  }
}
</script>
