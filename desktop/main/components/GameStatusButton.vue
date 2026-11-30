<template>
  <!-- Do not add scale animations to this: https://stackoverflow.com/a/35683068 -->
  <div class="relative inline-flex divide-x divide-zinc-900">
    <button
      type="button"
      @click="() => fetchStatusStyleData($props.status).action()"
      :disabled="status.type === 'Installed' && checkingDependencies"
      :class="[
        fetchStatusStyleData($props.status).style,
        showDropdown ? 'rounded-l-md' : 'rounded-md',
        'inline-flex uppercase font-display items-center gap-x-2 px-4 py-3 text-md font-semibold shadow-sm focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2',
      ]"
    >
      <component
        :is="fetchStatusStyleData($props.status).icon"
        class="-mr-0.5 size-5"
        aria-hidden="true"
      />
      {{ fetchStatusStyleData($props.status).buttonName }}
    </button>
    <Menu v-if="showDropdown" as="div" class="inline-block text-left grow">
      <div class="h-full">
        <MenuButton
          :class="[
            fetchStatusStyleData($props.status).style,
            'inline-flex w-full h-full justify-center items-center rounded-r-md px-1 py-2 text-sm font-semibold shadow-sm group',
            'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2',
          ]"
        >
          <ChevronDownIcon class="size-5" aria-hidden="true" />
        </MenuButton>
      </div>

      <transition
        enter-active-class="transition ease-out duration-100"
        enter-from-class="transform opacity-0 scale-95"
        enter-to-class="transform opacity-100 scale-100"
        leave-active-class="transition ease-in duration-75"
        leave-from-class="transform opacity-100 scale-100"
        leave-to-class="transform opacity-0 scale-95"
      >
        <MenuItems
          class="absolute left-0 top-full z-[500] mt-2 w-56 origin-top-left rounded-md bg-zinc-900 shadow-lg ring-1 ring-zinc-100/5 focus:outline-none"
        >
          <div class="py-1">
            <MenuItem v-if="installerPackage" v-slot="{ active }">
              <button
                type="button"
                @click="emit('rerun-installer')"
                :class="[
                  active ? 'bg-zinc-800 text-zinc-100' : 'text-zinc-400',
                  'inline-flex min-h-10 w-full items-center justify-between px-4 text-sm',
                ]"
              >
                Run installer again
                <WrenchIcon class="size-5" aria-hidden="true" />
              </button>
            </MenuItem>
            <MenuItem
              v-if="
                installerPackage &&
                !locateRequired &&
                status.type === 'Installed' &&
                status.install_type.type === InstalledType.Installed
              "
              v-slot="{ active }"
            >
              <button
                type="button"
                @click="emit('locate')"
                :class="[
                  active ? 'bg-zinc-800 text-zinc-100' : 'text-zinc-400',
                  'inline-flex min-h-10 w-full items-center justify-between px-4 text-sm',
                ]"
              >
                Change launch file…
                <FolderOpenIcon class="size-5" aria-hidden="true" />
              </button>
            </MenuItem>
            <MenuItem v-slot="{ active }">
              <button
                @click="() => emit('install')"
                :class="[
                  active
                    ? 'bg-zinc-800 text-zinc-100 outline-none'
                    : 'text-zinc-400',
                  'w-full px-4 py-2 text-sm inline-flex justify-between',
                ]"
              >
                Change version…
                <ArrowsRightLeftIcon class="size-5" />
              </button>
            </MenuItem>

            <MenuItem v-if="showOptions" v-slot="{ active }">
              <button
                @click="() => emit('options')"
                :class="[
                  active
                    ? 'bg-zinc-800 text-zinc-100 outline-none'
                    : 'text-zinc-400',
                  'w-full px-4 py-2 text-sm inline-flex justify-between',
                ]"
              >
                Options
                <Cog6ToothIcon class="size-5" />
              </button>
            </MenuItem>
            <MenuItem v-slot="{ active }">
              <button
                @click="() => emit('open-folder')"
                :class="[
                  active
                    ? 'bg-zinc-800 text-zinc-100 outline-none'
                    : 'text-zinc-400',
                  'w-full px-4 py-2 text-sm inline-flex items-center justify-between gap-x-2',
                ]"
              >
                {{
                  installerPackage &&
                  (locateRequired ||
                    (status.type === "Installed" &&
                      status.install_type.type === InstalledType.SetupRequired))
                    ? "Open installer folder"
                    : "Open game folder"
                }}
                <FolderOpenIcon class="size-5 shrink-0" />
              </button>
            </MenuItem>
            <MenuItem v-slot="{ active }">
              <button
                @click="() => emit('uninstall')"
                :class="[
                  active
                    ? 'bg-zinc-800 text-zinc-100 outline-none'
                    : 'text-zinc-400',
                  'w-full min-h-10 px-4 py-2 text-left text-sm inline-flex items-center justify-between gap-x-2',
                ]"
              >
                {{
                  installerPackage ? "Remove installer download" : "Uninstall"
                }}
                <TrashIcon class="size-5 shrink-0" aria-hidden="true" />
              </button>
            </MenuItem>
            <MenuItem v-if="showVerify !== false" v-slot="{ active }">
              <button
                type="button"
                @click="() => emit('verify')"
                :class="[
                  active
                    ? 'bg-zinc-800 text-zinc-100 outline-none'
                    : 'text-zinc-400',
                  'w-full min-h-10 px-4 py-2 text-left text-sm inline-flex items-center justify-between gap-x-2',
                ]"
              >
                Verify file integrity…
                <ShieldCheckIcon class="size-5 shrink-0" aria-hidden="true" />
              </button>
            </MenuItem>
          </div>
        </MenuItems>
      </transition>
    </Menu>
  </div>
</template>

<script setup lang="ts">
import {
  ArrowDownTrayIcon,
  ChevronDownIcon,
  PlayIcon,
  QueueListIcon,
  ServerIcon,
  StopIcon,
  WrenchIcon,
} from "@heroicons/vue/20/solid";

import type { Component } from "vue";
import {
  type EmptyGameStatusEnum,
  InstalledType,
  type GameStatus,
} from "~/types.js";
import { Menu, MenuButton, MenuItem, MenuItems } from "@headlessui/vue";
import {
  Cog6ToothIcon,
  FolderOpenIcon,
  ShieldCheckIcon,
  TrashIcon,
} from "@heroicons/vue/24/outline";
import { ArrowsRightLeftIcon } from "@heroicons/vue/24/solid";

const props = defineProps<{
  status: GameStatus;
  requiresUpdate?: boolean;
  updatingDependencies?: boolean;
  checkingDependencies?: boolean;
  showVerify?: boolean;
  installerPackage?: boolean;
  locateRequired?: boolean;
}>();
const emit = defineEmits<{
  (e: "install"): void;
  (e: "launch"): void;
  (e: "queue"): void;
  (e: "uninstall"): void;
  (e: "kill"): void;
  (e: "options"): void;
  (e: "open-folder"): void;
  (e: "resume"): void;
  (e: "update"): void;
  (e: "verify"): void;
  (e: "locate"): void;
  (e: "rerun-installer"): void;
}>();

interface StatusStyleData {
  style: string;
  buttonName: string;
  icon: Component;
  action: () => void;
}

function fetchStatusStyleData(status: GameStatus): StatusStyleData {
  if (status.type === "Installed") {
    if (props.checkingDependencies) {
      return {
        style: "bg-zinc-800 text-zinc-400 cursor-wait",
        buttonName: "Checking…",
        icon: ServerIcon,
        action: () => {},
      };
    }
    if (
      props.requiresUpdate &&
      status.install_type.type === InstalledType.Installed
    ) {
      return {
        style:
          "bg-blue-600 text-white hover:bg-blue-500 focus-visible:outline-blue-600",
        buttonName: props.updatingDependencies ? "Updating" : "Update",
        icon: ArrowDownTrayIcon,
        action: () =>
          props.updatingDependencies ? emit("queue") : emit("update"),
      };
    }
    if (status.install_type.type === InstalledType.Installed) {
      if (props.locateRequired)
        return {
          style:
            "bg-blue-600 text-white hover:bg-blue-500 focus-visible:outline-blue-600",
          buttonName: "Locate game",
          icon: FolderOpenIcon,
          action: () => emit("locate"),
        };
      return {
        style:
          "bg-green-600 text-white hover:bg-green-500 focus-visible:outline-green-600 hover:bg-green-500",
        buttonName: "Play",
        icon: PlayIcon,
        action: () => emit("launch"),
      };
    }
    if (status.install_type.type === InstalledType.SetupRequired) {
      return {
        style:
          "bg-yellow-600 text-white hover:bg-yellow-500 focus-visible:outline-yellow-600 hover:bg-yellow-500",
        buttonName: props.installerPackage ? "Run installer" : "Setup",
        icon: WrenchIcon,
        action: () => emit("launch"),
      };
    }
    if (status.install_type.type === InstalledType.PartiallyInstalled) {
      return {
        style:
          "bg-blue-600 text-white hover:bg-blue-500 focus-visible:outline-blue-600 hover:bg-blue-500",
        buttonName: status.install_type.companion_only ? "Update" : "Resume",
        icon: ArrowDownTrayIcon,
        action: () =>
          status.install_type.companion_only ? emit("update") : emit("resume"),
      };
    }
    throw "Non-exhaustive install type: " + JSON.stringify(status.install_type);
  }
  return {
    style: styles[status.type],
    buttonName: buttonNames[status.type],
    icon: buttonIcons[status.type],
    action: buttonActions[status.type],
  };
}

const showDropdown = computed(() => props.status.type === "Installed");

const showOptions = computed(
  () =>
    showDropdown.value &&
    props.status.type === "Installed" &&
    props.status.install_type.type !== InstalledType.PartiallyInstalled,
);

const styles: { [key in EmptyGameStatusEnum]: string } = {
  Remote:
    "bg-blue-600 text-white hover:bg-blue-500 focus-visible:outline-blue-600 hover:bg-blue-500",
  Queued:
    "bg-zinc-800 text-white hover:bg-zinc-700 focus-visible:outline-zinc-700 hover:bg-zinc-700",
  Downloading:
    "bg-zinc-800 text-white hover:bg-zinc-700 focus-visible:outline-zinc-700 hover:bg-zinc-700",
  Validating:
    "bg-zinc-800 text-white hover:bg-zinc-700 focus-visible:outline-zinc-700 hover:bg-zinc-700",
  Extracting:
    "bg-zinc-800 text-white hover:bg-zinc-700 focus-visible:outline-zinc-700",
  Updating:
    "bg-zinc-800 text-white hover:bg-zinc-700 focus-visible:outline-zinc-700 hover:bg-zinc-700",
  Uninstalling:
    "bg-zinc-800 text-white hover:bg-zinc-700 focus-visible:outline-zinc-700 hover:bg-zinc-700",
  Running:
    "bg-zinc-800 text-white hover:bg-zinc-700 focus-visible:outline-zinc-700 hover:bg-zinc-700",
};

const buttonNames: { [key in EmptyGameStatusEnum]: string } = {
  Remote: "Install",
  Queued: "Queued",
  Downloading: "Downloading",
  Validating: "Validating",
  Extracting: "Extracting",
  Updating: "Updating",
  Uninstalling: "Uninstalling",
  Running: "Stop",
};

const buttonIcons: { [key in EmptyGameStatusEnum]: Component } = {
  Remote: ArrowDownTrayIcon,
  Queued: QueueListIcon,
  Downloading: ArrowDownTrayIcon,
  Validating: ServerIcon,
  Extracting: ServerIcon,
  Updating: ArrowDownTrayIcon,
  Uninstalling: TrashIcon,
  Running: StopIcon,
};

const buttonActions: { [key in EmptyGameStatusEnum]: () => void } = {
  Remote: () => emit("install"),
  Queued: () => emit("queue"),
  Downloading: () => emit("queue"),
  Validating: () => emit("queue"),
  Extracting: () => emit("queue"),
  Updating: () => emit("queue"),
  Uninstalling: () => {},
  Running: () => emit("kill"),
};
</script>
