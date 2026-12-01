<template>
  <div
    class="featured-editor mx-auto w-full max-w-6xl space-y-6 py-3 antialiased"
  >
    <header class="flex flex-wrap items-end justify-between gap-x-6 gap-y-4">
      <div>
        <div
          class="flex items-center gap-2 text-xs font-semibold tracking-widest text-blue-300 uppercase"
        >
          <RectangleGroupIcon class="size-4" aria-hidden="true" />
          {{ t("featuredGames.eyebrow") }}
        </div>
        <h1
          class="mt-2 font-display text-3xl font-bold tracking-tight text-balance text-white sm:text-4xl"
        >
          {{ t("featuredGames.title") }}
        </h1>
        <p class="mt-2 max-w-xl text-sm/6 text-pretty text-zinc-400">
          {{ t("featuredGames.description") }}
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <NuxtLink
          to="/store"
          target="_blank"
          class="editor-button bg-zinc-800 text-zinc-200 hover:bg-zinc-700"
        >
          {{ t("featuredGames.viewStore") }}
          <ArrowTopRightOnSquareIcon
            class="size-4 text-zinc-400"
            aria-hidden="true"
          />
        </NuxtLink>
        <a
          v-if="!initialLineupError"
          href="#featured-game-picker"
          class="editor-button bg-zinc-800 text-zinc-200 hover:bg-zinc-700 lg:hidden"
        >
          <PlusIcon class="size-4 text-blue-300" aria-hidden="true" />
          {{ t("featuredGames.picker") }}
        </a>
        <button
          type="button"
          class="editor-button bg-blue-600 text-white hover:bg-blue-500 aria-disabled:bg-zinc-800 aria-disabled:text-zinc-400"
          :aria-disabled="!dirty || !canEdit || reloadRequired"
          @click="saveLineup"
        >
          <CheckIcon class="size-4" aria-hidden="true" />
          {{ saving ? t("featuredGames.saving") : t("featuredGames.save") }}
        </button>
      </div>
    </header>

    <p
      v-if="initialLineupError"
      role="alert"
      class="rounded-xl bg-zinc-950/55 p-5 text-sm text-zinc-300"
    >
      {{ t("featuredGames.lineupError") }}
      <button
        type="button"
        :disabled="reloading"
        class="editor-button ms-2 text-blue-300 hover:bg-zinc-800"
        @click="reloadLineup"
      >
        {{ t("featuredGames.retry") }}
      </button>
    </p>

    <template v-else>
      <div
        class="grid items-start gap-5 lg:grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)]"
      >
        <section class="editor-panel" aria-labelledby="lineup-heading">
          <div class="px-4 pt-4 pb-3 sm:px-5 sm:pt-5">
            <div
              class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2"
            >
              <h2
                id="lineup-heading"
                class="font-display text-lg font-semibold text-white"
              >
                {{ t("featuredGames.lineup") }}
              </h2>
              <span
                class="rounded-md bg-zinc-800 px-2 py-1 text-xs font-medium text-zinc-300 tabular-nums"
              >
                {{ t("featuredGames.slideCount", draft.length) }}
              </span>
            </div>
            <p class="mt-1 text-sm/5 text-pretty text-zinc-400">
              {{ t("featuredGames.orderHint") }}
            </p>

            <div
              class="lead-slide relative isolate mt-4 flex min-h-36 items-end overflow-hidden rounded-xl bg-[#141c2c] px-4 py-4 sm:px-5 sm:py-5"
            >
              <img
                v-if="lead?.mBannerObjectId && !bannerFailed"
                :key="lead.id"
                :src="useObject(lead.mBannerObjectId)"
                class="absolute inset-0 -z-20 size-full object-cover object-center"
                alt=""
                @error="bannerFailed = true"
              />
              <div
                class="absolute inset-0 -z-10 bg-linear-to-r from-[#111827] via-[#111827]/85 to-[#111827]/15"
                aria-hidden="true"
              />
              <RectangleGroupIcon
                v-if="!lead?.mBannerObjectId || bannerFailed"
                class="absolute end-5 top-1/2 -z-10 size-24 -translate-y-1/2 text-blue-300/25 sm:end-9"
                aria-hidden="true"
              />
              <div class="min-w-0">
                <div
                  class="inline-flex items-center gap-2 rounded bg-zinc-950/60 px-2 py-1 text-xs font-medium text-blue-200"
                >
                  <span
                    class="size-1.5 rounded-full bg-blue-300"
                    aria-hidden="true"
                  />
                  {{ t("featuredGames.firstSlide") }}
                </div>
                <p
                  class="mt-2 line-clamp-2 font-display text-xl font-bold tracking-tight text-balance text-white sm:text-2xl"
                >
                  {{ lead?.mName ?? t("featuredGames.emptyLineup") }}
                </p>
                <p v-if="!lead" class="mt-1 text-sm text-pretty text-zinc-300">
                  {{ t("featuredGames.emptyHint") }}
                </p>
              </div>
            </div>
          </div>

          <Draggable
            v-if="draft.length"
            v-model="draft"
            tag="ol"
            role="list"
            item-key="id"
            class="divide-y divide-white/5 px-3 pb-2 sm:px-4"
            handle=".lineup-handle"
            ghost-class="lineup-ghost"
            :disabled="!canEdit || draft.length < 2"
          >
            <template
              #item="{
                element: game,
                index,
              }: {
                element: FeaturedGame;
                index: number;
              }"
            >
              <li
                class="flex min-w-0 items-center gap-2 rounded-lg py-2 ps-1 sm:gap-3 sm:ps-2"
              >
                <span
                  class="lineup-handle -ms-2 -me-2 hidden size-10 shrink-0 cursor-grab touch-none items-center justify-center text-zinc-500 active:cursor-grabbing sm:flex"
                  aria-hidden="true"
                >
                  <svg class="size-4" viewBox="0 0 16 16" fill="currentColor">
                    <circle cx="6" cy="4" r="1" />
                    <circle cx="10" cy="4" r="1" />
                    <circle cx="6" cy="8" r="1" />
                    <circle cx="10" cy="8" r="1" />
                    <circle cx="6" cy="12" r="1" />
                    <circle cx="10" cy="12" r="1" />
                  </svg>
                </span>
                <span
                  class="w-6 shrink-0 text-center font-mono text-xs tabular-nums"
                  :class="index === 0 ? 'text-blue-300' : 'text-zinc-400'"
                  aria-hidden="true"
                >
                  {{ String(index + 1).padStart(2, "0") }}
                </span>
                <FeaturedGameIcon
                  :object-id="game.mIconObjectId"
                  class="size-9 sm:size-10"
                />
                <span
                  class="line-clamp-2 min-w-0 flex-1 text-sm font-medium text-zinc-100"
                  :title="game.mName"
                >
                  {{ game.mName }}
                </span>
                <div class="flex shrink-0">
                  <button
                    type="button"
                    class="icon-button text-zinc-400 hover:bg-zinc-800 hover:text-white"
                    :aria-disabled="!canEdit || index === 0"
                    :aria-label="
                      t('featuredGames.moveUp', { game: game.mName })
                    "
                    :title="t('featuredGames.moveUp', { game: game.mName })"
                    @click="moveGame(index, -1, $event)"
                  >
                    <ChevronUpIcon class="size-4" aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    class="icon-button text-zinc-400 hover:bg-zinc-800 hover:text-white"
                    :aria-disabled="!canEdit || index === draft.length - 1"
                    :aria-label="
                      t('featuredGames.moveDown', { game: game.mName })
                    "
                    :title="t('featuredGames.moveDown', { game: game.mName })"
                    @click="moveGame(index, 1, $event)"
                  >
                    <ChevronDownIcon class="size-4" aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    class="icon-button text-zinc-400 hover:bg-rose-950/70 hover:text-rose-300"
                    :aria-disabled="!canEdit"
                    :aria-label="
                      t('featuredGames.remove', { game: game.mName })
                    "
                    :title="t('featuredGames.remove', { game: game.mName })"
                    data-remove-game
                    @click="removeGame(game.id, $event)"
                  >
                    <XMarkIcon class="size-4" aria-hidden="true" />
                  </button>
                </div>
              </li>
            </template>
          </Draggable>

          <div
            class="flex min-h-14 flex-wrap items-center justify-between gap-x-2 border-t border-white/5 px-4 py-1 sm:px-5"
          >
            <p
              role="status"
              class="py-1 text-xs/5"
              :class="
                saveError
                  ? 'text-rose-300'
                  : dirty
                    ? 'text-amber-200'
                    : 'text-zinc-400'
              "
            >
              {{
                saveError ??
                (dirty
                  ? t("featuredGames.unsaved")
                  : t("featuredGames.upToDate"))
              }}
            </p>
            <button
              v-if="dirty || reloadRequired"
              type="button"
              :disabled="saving || reloading"
              class="editor-button -me-2 text-xs text-zinc-300 hover:bg-zinc-800 hover:text-white"
              @click="discardChanges"
            >
              {{ t("featuredGames.discard") }}
            </button>
          </div>
        </section>

        <section
          id="featured-game-picker"
          class="editor-panel scroll-mt-16"
          aria-labelledby="picker-heading"
          tabindex="-1"
        >
          <div class="px-4 pt-4 pb-3 sm:px-5 sm:pt-5">
            <h2
              id="picker-heading"
              class="font-display text-lg font-semibold text-white"
            >
              {{ t("featuredGames.picker") }}
            </h2>
            <p class="mt-1 text-sm/5 text-pretty text-zinc-400">
              {{ t("featuredGames.pickerHint") }}
            </p>
            <div class="relative mt-4">
              <MagnifyingGlassIcon
                class="pointer-events-none absolute start-3 top-3 size-5 text-zinc-400"
                aria-hidden="true"
              />
              <input
                ref="searchInput"
                v-model="search"
                type="search"
                maxlength="200"
                :aria-label="t('featuredGames.search')"
                :placeholder="t('featuredGames.search')"
                class="h-11 w-full rounded-lg bg-zinc-950 ps-10 pe-3 text-sm text-white ring-1 ring-inset ring-zinc-700 placeholder:text-zinc-400 focus:ring-blue-400 focus:outline-none"
              />
            </div>
          </div>

          <div :aria-busy="searching" class="px-3 pb-2 sm:px-4">
            <p v-if="searching" role="status" class="picker-message">
              {{ t("common.srLoading") }}
            </p>
            <div v-else-if="searchError" class="picker-message">
              <p role="alert">{{ t("featuredGames.searchError") }}</p>
              <button
                type="button"
                class="editor-button text-blue-300 hover:bg-zinc-800"
                @click="searchAttempt++"
              >
                {{ t("featuredGames.retry") }}
              </button>
            </div>
            <p
              v-else-if="!results?.games.length"
              role="status"
              class="picker-message"
            >
              {{
                searchTerm
                  ? t("featuredGames.noMatches")
                  : t("featuredGames.noGames")
              }}
            </p>
            <ul
              v-else
              role="list"
              :aria-label="t('featuredGames.results')"
              class="divide-y divide-white/5"
            >
              <li
                v-for="game in results.games"
                :key="game.id"
                class="flex items-center gap-3 px-1 py-1.5"
              >
                <FeaturedGameIcon
                  :object-id="game.mIconObjectId"
                  class="size-9"
                />
                <div class="min-w-0 flex-1">
                  <p
                    class="truncate text-sm font-medium text-zinc-100"
                    :title="game.mName"
                  >
                    {{ game.mName }}
                  </p>
                  <p class="truncate text-xs text-zinc-400">
                    {{ game.library.name }}
                  </p>
                </div>
                <button
                  type="button"
                  class="editor-button shrink-0 text-blue-300 hover:bg-blue-400/10 aria-disabled:text-zinc-400 aria-disabled:hover:bg-transparent"
                  :aria-disabled="!canEdit || selected.has(game.id)"
                  :aria-label="
                    selected.has(game.id)
                      ? t('featuredGames.addedGame', { game: game.mName })
                      : t('featuredGames.addGame', { game: game.mName })
                  "
                  @click="addGame(game)"
                >
                  <CheckIcon
                    v-if="selected.has(game.id)"
                    class="size-4"
                    aria-hidden="true"
                  />
                  <PlusIcon v-else class="size-4" aria-hidden="true" />
                  {{
                    selected.has(game.id)
                      ? t("featuredGames.added")
                      : t("common.add")
                  }}
                </button>
              </li>
            </ul>
          </div>

          <div
            v-if="skip > 0 || results?.nextSkip != null"
            class="flex items-center justify-between border-t border-white/5 px-3 py-1 sm:px-4"
          >
            <button
              type="button"
              class="icon-button text-zinc-400 hover:bg-zinc-800 hover:text-white"
              :aria-label="t('featuredGames.previousPage')"
              :title="t('featuredGames.previousPage')"
              :aria-disabled="
                searching || searchError || results?.previousSkip == null
              "
              @click="goToPage(results?.previousSkip)"
            >
              <ChevronLeftIcon
                class="size-4 rtl:rotate-180"
                aria-hidden="true"
              />
            </button>
            <p aria-live="polite" class="text-xs text-zinc-400 tabular-nums">
              {{ t("featuredGames.page", { page: results?.page ?? 1 }) }}
            </p>
            <button
              type="button"
              class="icon-button text-zinc-400 hover:bg-zinc-800 hover:text-white"
              :aria-label="t('featuredGames.nextPage')"
              :title="t('featuredGames.nextPage')"
              :aria-disabled="
                searching || searchError || results?.nextSkip == null
              "
              @click="goToPage(results?.nextSkip)"
            >
              <ChevronRightIcon
                class="size-4 rtl:rotate-180"
                aria-hidden="true"
              />
            </button>
          </div>
        </section>
      </div>
      <p class="sr-only" role="status">{{ announcement }}</p>
    </template>
  </div>
</template>

<script setup lang="ts">
import {
  ArrowTopRightOnSquareIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  MagnifyingGlassIcon,
  PlusIcon,
  RectangleGroupIcon,
  XMarkIcon,
} from "@heroicons/vue/24/outline";
import type { FetchError } from "ofetch";
import Draggable from "vuedraggable";
import type { FeaturedGame } from "~/server/internal/store/featured";

definePageMeta({ layout: "admin" });
const { t } = useI18n();
useHead({ title: () => t("featuredGames.title") });

const request = useRequestFetch();
const fetchLineup = () => request("/api/v1/admin/featured");
const lineupRequest = useAsyncData("featured-lineup", fetchLineup);
const gamesRequest = useAsyncData("featured-library", () =>
  request("/api/v1/admin/featured/games"),
);
const [lineup, library] = await Promise.all([lineupRequest, gamesRequest]);

const initialLineupError = ref(Boolean(lineup.error.value));
const saved = shallowRef(lineup.data.value ?? []);
const draft = ref([...saved.value]);
const savedIds = computed(() => saved.value.map(({ id }) => id));
const draftIds = computed(() => draft.value.map(({ id }) => id));
const dirty = computed(
  () =>
    draftIds.value.length !== savedIds.value.length ||
    draftIds.value.some((id, index) => id !== savedIds.value[index]),
);
const selected = computed(() => new Set(draftIds.value));
const lead = computed(() => draft.value[0]);
const bannerFailed = ref(false);
watch(
  () => lead.value?.id,
  () => (bannerFailed.value = false),
);

const saving = ref(false);
const reloading = ref(false);
const canEdit = computed(() => !saving.value && !reloading.value);
const saveError = ref<string | null>(null);
const reloadRequired = ref(false);
const announcement = ref("");
const searchInput = useTemplateRef<HTMLInputElement>("searchInput");

function addGame(game: FeaturedGame) {
  if (!canEdit.value || selected.value.has(game.id)) return;
  draft.value.push(game);
  announcement.value = t("featuredGames.addedGame", { game: game.mName });
}

function removeGame(id: string, event: MouseEvent) {
  if (!canEdit.value) return;
  const index = draft.value.findIndex((game) => game.id === id);
  if (index < 0) return;
  const row = (event.currentTarget as HTMLButtonElement).closest("li");
  const nextRow = row?.nextElementSibling ?? row?.previousElementSibling;
  const [game] = draft.value.splice(index, 1);
  announcement.value = t("featuredGames.removedGame", { game: game.mName });
  nextTick(() => {
    if (document.activeElement !== document.body) return;
    const nextButton =
      nextRow?.querySelector<HTMLButtonElement>("[data-remove-game]");
    (nextButton ?? searchInput.value)?.focus();
  });
}

function moveGame(index: number, direction: -1 | 1, event: MouseEvent) {
  const position = index + direction;
  if (!canEdit.value || position < 0 || position >= draft.value.length) return;
  const button = event.currentTarget as HTMLButtonElement;
  const [game] = draft.value.splice(index, 1);
  draft.value.splice(position, 0, game);
  announcement.value = t("featuredGames.moved", {
    game: game.mName,
    position: position + 1,
  });
  nextTick(() => {
    if (document.activeElement === document.body) button.focus();
  });
}

async function saveLineup() {
  if (!dirty.value || !canEdit.value || reloadRequired.value) return;
  saving.value = true;
  saveError.value = null;
  try {
    await request("/api/v1/admin/featured", {
      method: "PUT",
      body: { ids: draftIds.value, previousIds: savedIds.value },
    });
    saved.value = [...draft.value];
  } catch (error) {
    const status = (error as FetchError).statusCode;
    reloadRequired.value = status === 409 || status === 422;
    saveError.value =
      status === 409
        ? t("featuredGames.conflict")
        : status === 422
          ? t("featuredGames.unavailable")
          : t("featuredGames.saveError");
  } finally {
    saving.value = false;
  }
}

async function reloadLineup() {
  if (!canEdit.value) return;
  reloading.value = true;
  try {
    saved.value = await fetchLineup();
    draft.value = [...saved.value];
    initialLineupError.value = false;
    reloadRequired.value = false;
    saveError.value = null;
  } catch {
    saveError.value = t("featuredGames.lineupError");
  } finally {
    reloading.value = false;
  }
}

function discardChanges() {
  if (!canEdit.value) return;
  if (reloadRequired.value) return reloadLineup();
  draft.value = [...saved.value];
  saveError.value = null;
}

onBeforeRouteLeave(
  () => !dirty.value || window.confirm(t("featuredGames.leave")),
);
useEventListener("beforeunload", (event: BeforeUnloadEvent) => {
  if (!dirty.value) return;
  event.preventDefault();
  event.returnValue = true;
});

const search = ref("");
const searchTerm = computed(() => search.value.trim());
const skip = ref(0);
const searchAttempt = ref(0);
const searching = ref(false);
const searchError = ref(Boolean(library.error.value));
const results = shallowRef(library.data.value);

function goToPage(offset: number | null | undefined) {
  if (!searching.value && !searchError.value && offset != null)
    skip.value = offset;
}

watch(
  [searchTerm, skip, searchAttempt],
  ([q, offset], [oldQuery], onCleanup) => {
    if (q !== oldQuery && offset > 0) {
      skip.value = 0;
      return;
    }

    searching.value = true;
    searchError.value = false;
    const controller = new AbortController();
    const timer = setTimeout(
      async () => {
        try {
          const page = await request("/api/v1/admin/featured/games", {
            query: { q, skip: offset },
            signal: controller.signal,
          });
          if (!controller.signal.aborted) results.value = page;
        } catch {
          if (!controller.signal.aborted) searchError.value = true;
        } finally {
          if (!controller.signal.aborted) searching.value = false;
        }
      },
      q !== oldQuery ? 200 : 0,
    );
    onCleanup(() => {
      clearTimeout(timer);
      controller.abort();
    });
  },
);
</script>

<style scoped>
@reference "~/assets/tailwindcss.css";

.editor-panel {
  @apply min-w-0 rounded-2xl bg-zinc-950/55 shadow-lg shadow-black/10 ring-1 ring-white/8;
}

.lead-slide {
  @apply outline outline-white/10 -outline-offset-1;
  box-shadow: inset 3px 0 0 var(--color-blue-400);
}

.editor-button,
.icon-button {
  @apply inline-flex min-h-11 items-center justify-center rounded-md font-semibold outline-blue-400 transition-[background-color,color,scale] duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 active:scale-[0.96] disabled:pointer-events-none disabled:opacity-50 aria-disabled:cursor-default aria-disabled:active:scale-100 motion-reduce:transition-none sm:min-h-10;
}

.editor-button {
  @apply gap-1.5 px-3 text-sm;
}

.icon-button {
  @apply min-w-11 aria-disabled:text-zinc-600 aria-disabled:hover:bg-transparent sm:min-w-10;
}

.picker-message {
  @apply px-2 py-6 text-sm text-pretty text-zinc-400;
}

.lineup-ghost {
  @apply bg-blue-400/10 opacity-60;
}
</style>
