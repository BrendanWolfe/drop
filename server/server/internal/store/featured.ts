import { type } from "arktype";
import type { Prisma } from "~/prisma/client/client";

export const featuredGamesWhere = {
  featured: true,
  type: "Game",
} satisfies Prisma.GameWhereInput;

export const featuredGamesOrder = [
  // A game starred from the library is appended after the curated lineup.
  { featuredPosition: { sort: "asc", nulls: "last" } },
  { created: "desc" },
  { id: "asc" },
] satisfies Prisma.GameOrderByWithRelationInput[];

export const featuredGameSelect = {
  id: true,
  mName: true,
  mIconObjectId: true,
  mBannerObjectId: true,
  library: { select: { name: true } },
} satisfies Prisma.GameSelect;

export type FeaturedGame = Prisma.GameGetPayload<{
  select: typeof featuredGameSelect;
}>;

const lineupIds = type("(0 < string <= 255)[]").narrow(
  (ids, ctx) =>
    ids.length === new Set(ids).size || ctx.mustBe("unique game IDs"),
);

export const featuredLineupBody = type({
  ids: lineupIds,
  previousIds: lineupIds,
});

export function sameLineup(a: readonly string[], b: readonly string[]) {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}
