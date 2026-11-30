<template>
  <details
    v-if="supportFiles.length"
    class="mt-4 max-w-2xl rounded-xl bg-zinc-900/90 p-4 text-sm text-zinc-300 ring-1 ring-white/10"
  >
    <summary class="cursor-pointer font-semibold text-zinc-100">
      Installer files
    </summary>
    <p class="mt-2 text-zinc-400">
      These support files were downloaded with the installer.
    </p>
    <ul class="mt-2 list-inside list-disc space-y-1">
      <li
        v-for="file in supportFiles"
        :key="file.name"
        class="flex items-center justify-between gap-2"
      >
        <span class="break-all">{{ file.name }}</span>
        <button
          v-if="file.path"
          type="button"
          class="min-h-10 shrink-0 px-2 text-blue-300 hover:underline"
          :aria-label="`Copy path for ${file.name}`"
          @click="copyPath({ ...file, key: `installer:${file.name}` }, $event)"
        >
          {{ copiedFile === `installer:${file.name}` ? "Copied" : "Copy path" }}
        </button>
      </li>
    </ul>
  </details>
  <p v-if="copyError" role="alert" class="mt-2 text-sm text-amber-200">
    {{ copyError }}
  </p>
  <section
    v-if="rows.length || loadError || inputError"
    aria-labelledby="installer-files-title"
    class="mt-4 max-w-2xl space-y-3 rounded-xl bg-zinc-900/90 p-4 ring-1 ring-white/10"
  >
    <div>
      <h2
        id="installer-files-title"
        class="text-sm font-semibold text-zinc-100"
      >
        Companion files
      </h2>
      <p class="mt-1 text-sm text-zinc-400">
        If the installer asks for a file or folder, copy its path and paste it
        into the installer’s picker.
      </p>
    </div>
    <p v-if="loadError" role="alert" class="text-sm text-red-300">
      {{ loadError }}
    </p>
    <p v-if="inputError" role="alert" class="text-sm text-red-300">
      Could not check the installed library games.
      <button
        type="button"
        class="min-h-10 px-2 text-blue-300 underline"
        @click="refresh"
      >
        Try again
      </button>
    </p>
    <ul v-if="rows.length" class="space-y-2">
      <li
        v-for="file in rows"
        :key="file.key"
        class="flex flex-wrap items-end gap-2 rounded-lg bg-zinc-800/80 p-2"
      >
        <div class="min-w-0 flex-1 space-y-1">
          <label class="block space-y-1">
            <span
              class="block break-all px-1 text-sm font-medium text-zinc-100"
              >{{ file.name }}</span
            >
            <span v-if="file.source" class="block px-1 text-xs text-zinc-400"
              >{{ file.source.gameName }} · {{ file.source.versionName }} ·
              {{ file.status }}</span
            >
            <span
              v-else-if="file.status"
              class="block px-1 text-xs text-zinc-400"
              >{{ file.status }}</span
            >
            <span
              v-if="file.alternate"
              class="block px-1 text-xs text-amber-200"
            >
              This file does not satisfy the version pin. Use it only if it
              works with this installer.
            </span>
            <input
              v-if="file.path && !file.copy_paths?.length"
              :value="file.path"
              :title="file.path"
              readonly
              class="block w-full min-w-0 rounded-md border-0 bg-zinc-950/60 px-2 py-2 font-mono text-xs text-zinc-300 focus:ring-2 focus:ring-blue-400"
              @click="($event.currentTarget as HTMLInputElement).select()"
            />
          </label>
          <div v-if="file.progress" class="space-y-1.5 px-1 pb-1 pt-1.5">
            <div
              class="flex flex-wrap justify-between gap-x-3 gap-y-1 text-xs tabular-nums text-zinc-300"
            >
              <span
                v-if="file.progress.percent !== undefined"
                class="font-medium text-zinc-100"
              >
                {{ file.progress.percent }}%
              </span>
              <span v-if="file.progress.eta">{{ file.progress.eta }}</span>
            </div>
            <div
              role="progressbar"
              :aria-label="`${file.name} download progress`"
              :aria-valuenow="file.progress.percent"
              aria-valuemin="0"
              aria-valuemax="100"
              class="h-1.5 overflow-hidden rounded-full bg-zinc-950/60"
            >
              <div
                class="h-full rounded-full bg-blue-500 transition-[width] duration-300 motion-reduce:transition-none"
                :style="{ width: `${file.progress.percent ?? 0}%` }"
              />
            </div>
          </div>
        </div>
        <button
          v-if="file.path && !file.copy_paths?.length"
          type="button"
          :aria-label="`${file.alternate ? 'Copy installed path' : 'Copy path'} for ${file.name}`"
          class="min-h-10 min-w-24 shrink-0 rounded-md bg-zinc-700 px-3 text-sm font-medium text-zinc-100 hover:bg-zinc-600 focus-visible:outline focus-visible:outline-2 focus-visible:outline-blue-400"
          @click="copyPath(file, $event)"
        >
          {{
            copiedFile === file.key
              ? "Copied"
              : file.alternate
                ? "Copy installed path"
                : "Copy path"
          }}
        </button>
        <Menu v-if="file.folderPath" as="div" class="relative shrink-0">
          <MenuButton
            type="button"
            :aria-label="`More actions for ${file.name}`"
            title="More actions"
            class="flex size-10 items-center justify-center rounded-md bg-zinc-700 text-zinc-100 hover:bg-zinc-600 focus-visible:outline focus-visible:outline-2 focus-visible:outline-blue-400 motion-safe:transition-transform active:scale-[0.96]"
          >
            <EllipsisHorizontalIcon class="size-5" aria-hidden="true" />
          </MenuButton>
          <MenuItems
            class="absolute right-0 top-full z-10 mt-1 w-52 rounded-lg bg-zinc-800 p-1 text-sm text-zinc-100 shadow-lg ring-1 ring-white/10 focus:outline-none"
          >
            <MenuItem as="template" v-slot="{ active }">
              <button
                type="button"
                class="flex min-h-10 w-full items-center gap-2 rounded-md px-2 text-left"
                :class="active ? 'bg-zinc-700' : ''"
                @click="copyFolder(file)"
              >
                <ClipboardDocumentIcon class="size-4" aria-hidden="true" /> Copy
                folder location
              </button>
            </MenuItem>
            <MenuItem as="template" v-slot="{ active }">
              <button
                type="button"
                class="flex min-h-10 w-full items-center gap-2 rounded-md px-2 text-left"
                :class="active ? 'bg-zinc-700' : ''"
                @click="openFolder(file)"
              >
                <FolderOpenIcon class="size-4" aria-hidden="true" /> Open folder
              </button>
            </MenuItem>
            <MenuItem
              v-if="file.asset_id && versionId && !running"
              as="template"
              v-slot="{ active }"
            >
              <button
                type="button"
                class="flex min-h-10 w-full items-center gap-2 rounded-md px-2 text-left text-red-300"
                :class="active ? 'bg-red-500/15' : ''"
                @click="confirmDelete(file)"
              >
                <TrashIcon class="size-4" aria-hidden="true" /> Delete download
              </button>
            </MenuItem>
          </MenuItems>
        </Menu>
        <NuxtLink
          v-if="file.source && (!file.path || file.alternate)"
          :to="{ path: '/store', query: { gameId: file.source.gameId } }"
          class="inline-flex min-h-10 items-center px-2 text-sm font-medium text-blue-300 hover:underline"
          >View source game</NuxtLink
        >
        <ul
          v-if="file.copy_paths?.length"
          class="w-full space-y-1.5"
          :aria-label="`Copy paths for ${file.name}`"
        >
          <li
            v-for="(entry, index) in file.copy_paths"
            :key="`${file.key}:${index}`"
            class="flex flex-wrap items-end gap-2 rounded-md bg-zinc-900/70 p-2"
          >
            <label class="min-w-0 flex-1 space-y-1">
              <span
                class="block break-words text-xs font-medium text-zinc-200"
                >{{ entry.name }}</span
              >
              <input
                v-if="entry.path"
                :value="entry.path"
                :title="entry.path"
                readonly
                class="block w-full min-w-0 rounded border-0 bg-zinc-950/60 px-2 py-2 font-mono text-xs text-zinc-300 focus:ring-2 focus:ring-blue-400"
                @click="($event.currentTarget as HTMLInputElement).select()"
              />
              <span v-else-if="file.path" class="block text-xs text-amber-200"
                >File path unavailable</span
              >
            </label>
            <button
              v-if="entry.path"
              type="button"
              class="min-h-10 min-w-24 shrink-0 rounded-md bg-zinc-700 px-3 text-sm font-medium text-zinc-100 hover:bg-zinc-600 focus-visible:outline focus-visible:outline-2 focus-visible:outline-blue-400"
              :aria-label="`Copy path for ${entry.name}`"
              @click="
                copyPath({ ...entry, key: `${file.key}:${index}` }, $event)
              "
            >
              {{
                copiedFile === `${file.key}:${index}` ? "Copied" : "Copy path"
              }}
            </button>
          </li>
        </ul>
      </li>
    </ul>
    <button
      v-if="canRetry"
      type="button"
      :disabled="retrying"
      class="min-h-10 rounded-md bg-zinc-800 px-3 text-sm font-medium text-zinc-100 hover:bg-zinc-700 disabled:opacity-50"
      @click="retry"
    >
      {{ retrying ? "Checking companion files…" : "Download missing files" }}
    </button>
    <p
      v-if="downloadError"
      role="alert"
      class="whitespace-pre-line text-sm text-amber-200"
    >
      {{ downloadError }}
    </p>
    <p v-if="folderNotice" role="status" class="text-xs text-emerald-300">
      {{ folderNotice }}
    </p>
    <p v-if="cleanupNotice" role="status" class="text-xs text-zinc-400">
      Temporary companion files were removed after setup. You can download them
      again to rerun the installer.
    </p>
    <p v-if="actionError" role="alert" class="text-sm text-red-300">
      {{ actionError }}
    </p>
    <p role="status" class="sr-only">{{ copiedFile ? "Path copied" : "" }}</p>
  </section>
  <ModalTemplate
    :model-value="!!deleting"
    @update:model-value="if (!$event && !deletingBusy) deleting = undefined;"
  >
    <template #default>
      <DialogTitle class="break-words text-base font-semibold text-zinc-100"
        >Delete “{{ deleting?.name }}”?</DialogTitle
      >
      <p class="text-sm text-zinc-400">
        This removes the downloaded companion files from this computer. It does
        not remove the installer or the installed game. You can download the
        files again later.
      </p>
      <p v-if="deleting?.shared" class="text-sm text-amber-200">
        Other installers that use this download will also lose access to it.
      </p>
      <p v-if="deleting?.grouped" class="text-sm text-amber-200">
        This ZIP is one download. All listed paths from it will be unavailable
        until you download it again.
      </p>
      <p v-if="deleteError" role="alert" class="text-sm text-red-300">
        {{ deleteError }}
      </p>
    </template>
    <template #buttons>
      <button
        :disabled="deletingBusy"
        :aria-busy="deletingBusy"
        type="button"
        class="inline-flex min-h-10 items-center rounded-md bg-red-700 px-3 text-sm font-semibold text-white hover:bg-red-600 focus-visible:outline focus-visible:outline-2 focus-visible:outline-red-300 disabled:opacity-50"
        @click="deleteFile"
      >
        {{ deletingBusy ? "Deleting…" : "Delete download" }}
      </button>
      <button
        type="button"
        :disabled="deletingBusy"
        class="min-h-10 rounded-md px-3 text-sm font-medium text-zinc-100 hover:bg-zinc-700 disabled:opacity-50"
        @click="deleting = undefined"
      >
        Cancel
      </button>
    </template>
  </ModalTemplate>
</template>

<script setup lang="ts">
import {
  DialogTitle,
  Menu,
  MenuButton,
  MenuItem,
  MenuItems,
} from "@headlessui/vue";
import {
  ClipboardDocumentIcon,
  EllipsisHorizontalIcon,
  FolderOpenIcon,
  TrashIcon,
} from "@heroicons/vue/20/solid";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { DownloadableType } from "~/types";
import { companionTransfer } from "~/utils/installer-companion-progress";

type CompanionFile = {
  name: string;
  path: string | null;
  asset_id: string | null;
  queued: boolean;
  folder_path: string | null;
  shared: boolean;
  copy_paths?: CompanionCopyPath[];
};
type CompanionCopyPath = { name: string; path: string | null };
type LibraryInput = {
  gameId: string;
  gameName: string;
  versionId: string;
  versionName: string;
  kind: "file" | "folder";
  path: string;
  name?: string;
  copyPath: string | null;
  installedCopyPath?: string | null;
  folderPath: string | null;
  status: { type: keyof typeof inputStatus };
};
const inputStatus = {
  ready: "",
  downloadNeeded: "Not downloaded yet",
  wrongVersion: "A different version is installed",
  busy: "Source game is queued or in use",
  missing: "File or folder not found. Check the source game’s files.",
};
type FileRow = {
  key: string;
  name: string;
  path: string | null;
  folderPath?: string | null;
  asset_id?: string | null;
  shared?: boolean;
  alternate?: boolean;
  source?: LibraryInput;
  status?: string;
  progress?: { percent: number | undefined; eta: string | undefined };
  copy_paths?: CompanionCopyPath[];
};
const props = defineProps<{
  gameId: string;
  versionId?: string;
  running: boolean;
}>();
const files = ref<CompanionFile[]>([]);
const supportFiles = computed(() =>
  files.value.filter((file) => !file.asset_id),
);
const inputs = ref<LibraryInput[]>([]);
const queue = useQueueState();
const rows = computed<FileRow[]>(() => [
  ...files.value
    .filter((file) => file.asset_id)
    .map((file) => {
      const transfer =
        !file.path && file.asset_id
          ? companionTransfer(queue.value, {
              id: props.gameId,
              version: file.asset_id,
              downloadType: DownloadableType.InstallerAsset,
            })
          : undefined;
      return {
        ...file,
        folderPath: file.folder_path,
        key: file.asset_id ?? `bundled:${file.name}`,
        status: file.path
          ? "Ready to use"
          : file.queued
            ? "In the download queue"
            : "Not downloaded yet",
        ...transfer,
      };
    }),
  ...inputs.value.map((source) => {
    const transfer = source.copyPath
      ? undefined
      : companionTransfer(queue.value, {
          id: source.gameId,
          version: source.versionId,
          downloadType: DownloadableType.Game,
        });
    return {
      key: `${source.versionId}:${source.kind}:${source.path}`,
      name: source.name || source.path || "Game folder",
      path: source.copyPath ?? source.installedCopyPath ?? null,
      folderPath: source.folderPath,
      alternate: !source.copyPath && !!source.installedCopyPath,
      status: source.copyPath
        ? "Ready to use"
        : inputStatus[source.status.type],
      ...transfer,
      source,
    };
  }),
]);
const copiedFile = ref("");
const loadError = ref("");
const inputError = ref(false);
const copyError = ref("");
const folderNotice = ref("");
const cleanupNotice = ref(false);
const actionError = ref("");
const deleting = ref<{
  name: string;
  assetId: string;
  versionId: string;
  shared?: boolean;
  grouped?: boolean;
}>();
const deletingBusy = ref(false);
const deleteError = ref("");
const downloadError = ref("");
const retrying = ref(false);
const canRetry = computed(
  () =>
    files.value.some((file) => file.asset_id && !file.path && !file.queued) ||
    inputs.value.some(
      ({ status }) =>
        status.type === "downloadNeeded" || status.type === "missing",
    ),
);
let request = 0;
const unlisteners: (() => void)[] = [];
let disposed = false;

async function refresh() {
  const id = ++request;
  const args = { id: props.gameId };
  const [bundled, reused] = await Promise.allSettled([
    invoke<CompanionFile[]>("fetch_installer_companion_files", args),
    invoke<LibraryInput[]>("fetch_installer_library_inputs", args),
  ]);
  if (disposed || id !== request) return;
  files.value = bundled.status === "fulfilled" ? bundled.value : [];
  inputs.value = reused.status === "fulfilled" ? reused.value : [];
  loadError.value =
    bundled.status === "rejected"
      ? "Could not read the downloaded files. Try opening the installer folder from the game menu."
      : "";
  inputError.value = reused.status === "rejected";
  if (
    !inputError.value &&
    !loadError.value &&
    inputs.value.every((input) => input.copyPath) &&
    files.value.every((file) => file.path)
  )
    downloadError.value = "";
}

async function retry() {
  retrying.value = true;
  downloadError.value = "";
  try {
    await invoke("retry_installer_companions", { id: props.gameId });
  } catch (cause) {
    downloadError.value = String(cause);
  } finally {
    retrying.value = false;
    void refresh();
  }
}

watch(() => props.running, refresh);
watch(() => props.versionId, refresh);
onMounted(() => {
  void refresh();
  window.addEventListener("focus", refresh);
  for (const listener of [
    listen("update_library", refresh),
    listen<string>("installer_assets_changed", ({ payload }) => {
      if (payload === props.gameId) void refresh();
    }),
    listen<string>("installer_companions_cleaned", ({ payload }) => {
      if (payload !== props.gameId) return;
      cleanupNotice.value = true;
      void refresh();
    }),
    listen<[string, string]>("installer_companion_error", ({ payload }) => {
      if (payload[0] === props.gameId) downloadError.value = payload[1];
    }),
  ]) {
    void listener
      .then((stop) => {
        if (disposed) stop();
        else unlisteners.push(stop);
      })
      .catch(() => {});
  }
});
onUnmounted(() => {
  disposed = true;
  unlisteners.forEach((stop) => stop());
  window.removeEventListener("focus", refresh);
});

async function copyPath(file: FileRow, event: MouseEvent) {
  if (!file.path) return;
  const button = event.currentTarget as HTMLButtonElement;
  const input = button.closest("li")?.querySelector("input");
  copyError.value = "";
  folderNotice.value = "";
  copiedFile.value = "";
  try {
    if (!navigator.clipboard) throw new Error("Clipboard API unavailable");
    await navigator.clipboard.writeText(file.path);
  } catch {
    input?.focus();
    input?.select();
    try {
      // Some desktop webviews do not expose the async Clipboard API.
      if (!input || !document.execCommand("copy"))
        throw new Error("Copy failed");
      button.focus();
    } catch {
      copyError.value =
        "Could not copy automatically. Use your system’s copy shortcut on the selected path.";
      return;
    }
  }
  copiedFile.value = file.key;
}

async function copyFolder(file: FileRow) {
  if (!file.folderPath) return;
  actionError.value = "";
  folderNotice.value = "";
  try {
    if (!navigator.clipboard) throw new Error("Clipboard API unavailable");
    await navigator.clipboard.writeText(file.folderPath);
  } catch {
    const field = document.createElement("textarea");
    const previous = document.activeElement as HTMLElement | null;
    field.value = file.folderPath;
    field.readOnly = true;
    field.className = "sr-only";
    document.body.append(field);
    field.select();
    try {
      if (!document.execCommand("copy")) throw new Error("Copy failed");
    } catch {
      actionError.value =
        "Could not copy the folder location. Open the folder to copy its location from your file manager.";
      return;
    } finally {
      field.remove();
      previous?.focus();
    }
  }
  folderNotice.value = `Copied folder location for ${file.name}.`;
}

async function openFolder(file: FileRow) {
  if (!file.folderPath) return;
  actionError.value = "";
  try {
    await invoke("open_fs", { path: file.folderPath });
  } catch (cause) {
    actionError.value = `Could not open the folder for ${file.name}: ${cause}`;
  }
}

function confirmDelete(file: FileRow) {
  if (!props.versionId || !file.asset_id) return;
  deleteError.value = "";
  deleting.value = {
    name: file.name,
    assetId: file.asset_id,
    versionId: props.versionId,
    shared: file.shared,
    grouped: !!file.copy_paths?.length,
  };
}

async function deleteFile() {
  if (!deleting.value || deletingBusy.value) return;
  const { assetId, versionId } = deleting.value;
  deletingBusy.value = true;
  deleteError.value = "";
  try {
    await invoke("delete_installer_companion", {
      id: props.gameId,
      assetId,
      versionId,
    });
    deleting.value = undefined;
    folderNotice.value = "";
  } catch (cause) {
    deleteError.value = String(cause);
  } finally {
    deletingBusy.value = false;
    void refresh();
  }
}
</script>
