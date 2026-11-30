<template>
  <Teleport to="body">
    <div
      ref="panel"
      class="fixed z-[520] max-h-[calc(100dvh-1rem)] w-60 max-w-[calc(100vw-1rem)] overflow-y-auto rounded-xl bg-zinc-900 p-1.5 shadow-xl shadow-black/50 ring-1 ring-white/10"
      role="menu"
      :aria-label="`Actions for ${title}`"
      :style="position"
      @keydown="onKey"
      @contextmenu.prevent
    >
      <div
        class="truncate px-2.5 pb-2 pt-1.5 text-xs font-semibold text-zinc-400"
        :title="title"
        aria-hidden="true"
      >
        {{ title }}
      </div>
      <div
        v-for="(group, index) in groups"
        :key="index"
        role="none"
        :class="index ? 'mt-1 border-t border-zinc-700/70 pt-1' : ''"
      >
        <button
          v-for="item in group"
          :key="item.id"
          type="button"
          role="menuitem"
          tabindex="-1"
          class="flex min-h-10 w-full items-center rounded-md px-2.5 text-left text-sm outline-none hover:bg-zinc-800 focus:bg-zinc-800 focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-blue-400"
          :class="item.danger ? 'text-red-300' : 'text-zinc-100'"
          @click="emit('select', item.id)"
        >
          {{ item.label }}
        </button>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import type { CSSProperties } from "vue";
import {
  libraryMenuPosition,
  type LibraryMenuAction,
  type LibraryMenuItem,
} from "~/utils/library-actions";

const props = defineProps<{
  title: string;
  x: number;
  y: number;
  groups: LibraryMenuItem[][];
}>();
const emit = defineEmits<{
  select: [LibraryMenuAction];
  close: [restoreFocus: boolean];
}>();
const panel = ref<HTMLElement>();
const position = ref<CSSProperties>({
  left: "0px",
  top: "0px",
  visibility: "hidden",
});
const menuButtons = () =>
  Array.from(
    panel.value?.querySelectorAll<HTMLButtonElement>("[role=menuitem]") ?? [],
  );

function placeMenu() {
  if (!panel.value) return;
  const { width, height } = panel.value.getBoundingClientRect();
  const { left, top } = libraryMenuPosition(
    props.x,
    props.y,
    width,
    height,
    innerWidth,
    innerHeight,
  );
  position.value = {
    left: `${left}px`,
    top: `${top}px`,
    visibility: "visible",
  };
}

function onKey(event: KeyboardEvent) {
  if (event.key === "Escape" || event.key === "Tab") {
    if (event.key === "Escape") event.preventDefault();
    emit("close", true);
    return;
  }
  const items = menuButtons();
  const index = items.indexOf(document.activeElement as HTMLButtonElement);
  const next =
    event.key === "ArrowDown"
      ? (index + 1) % items.length
      : event.key === "ArrowUp"
        ? (index - 1 + items.length) % items.length
        : event.key === "Home"
          ? 0
          : event.key === "End"
            ? items.length - 1
            : undefined;
  if (next !== undefined) {
    event.preventDefault();
    items[next]?.focus();
  }
}

function outside(event: PointerEvent) {
  if (event.target instanceof Node && !panel.value?.contains(event.target))
    emit("close", false);
}

const close = () => emit("close", false);
onMounted(async () => {
  document.addEventListener("pointerdown", outside);
  window.addEventListener("resize", placeMenu);
  window.addEventListener("blur", close);
  placeMenu();
  await nextTick();
  menuButtons()[0]?.focus({ preventScroll: true });
});
watch(() => props.groups, placeMenu, { flush: "post" });
onBeforeUnmount(() => {
  document.removeEventListener("pointerdown", outside);
  window.removeEventListener("resize", placeMenu);
  window.removeEventListener("blur", close);
});
</script>
