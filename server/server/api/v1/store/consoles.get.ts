import aclManager from "~/server/internal/acls";
import prisma from "~/server/internal/db/database";
import { getAgeRestrictionFilter } from "~/server/internal/utils/ageRestrictions";
import { getGameTypeFilter } from "~/server/internal/store/filters";
import { recompVersionWhere } from "~/server/internal/library/installer-classification";

export default defineEventHandler(async (h3) => {
  const user = await aclManager.getUserACL(h3, ["store:read"]);
  if (!user) throw createError({ statusCode: 403 });
  const { kind } = getQuery(h3);
  if (kind !== undefined && kind !== "emulated" && kind !== "recomp")
    throw createError({
      statusCode: 400,
      message: "Invalid console filter type.",
    });
  const ageFilter = await getAgeRestrictionFilter(user.id, user.admin);

  return prisma.consoleType.findMany({
    where:
      kind === "recomp"
        ? {
            recompVersions: {
              some: {
                ...recompVersionWhere,
                game: { ...ageFilter, type: "Game" },
              },
            },
          }
        : {
            games: {
              some: {
                ...ageFilter,
                type: "Game",
                ...(kind
                  ? getGameTypeFilter("emulated")
                  : { isEmulated: true }),
              },
            },
          },
    select: { id: true, name: true },
    orderBy: { name: "asc" },
  });
});
