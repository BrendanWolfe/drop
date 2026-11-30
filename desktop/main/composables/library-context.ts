import type { InjectionKey, Ref } from "vue";
import type { Collection, Game } from "~/types";
import type { LibraryAction } from "~/utils/library-actions";

export type LibrarySnapshot = {
  library: Game[];
  collections: Collection[];
  other: Game[];
  missing: Game[];
};

type ActionRequest = { gameId: string; path: string; action: LibraryAction };
type LibraryContext = {
  snapshot: Ref<LibrarySnapshot | undefined>;
  request: Ref<ActionRequest | undefined>;
  manage: (game: Game, confirmRemoval?: boolean) => void;
};

export const libraryContextKey: InjectionKey<LibraryContext> =
  Symbol("library");

export function useLibraryContext() {
  const context = inject(libraryContextKey);
  if (!context) throw new Error("Library context is unavailable");
  return context;
}

// A sidebar action is an in-memory request, not a URL that can launch a game.
// Let the destination page run its normal dependency checks and dialogs.
export function useLibraryPageActions(
  gameId: string,
  actions: Partial<Record<LibraryAction, () => unknown>>,
) {
  const { request } = useLibraryContext();
  const router = useRouter();
  let stop: (() => void) | undefined;
  onMounted(() => {
    stop = watch(
      request,
      (pending) => {
        if (
          !pending ||
          pending.gameId !== gameId ||
          router.currentRoute.value.path !== pending.path
        )
          return;
        request.value = undefined;
        void actions[pending.action]?.();
      },
      { immediate: true, flush: "post" },
    );
  });
  onBeforeUnmount(() => stop?.());
}
