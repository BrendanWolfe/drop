import { ArkErrors } from "arktype";
import { Prisma } from "~/prisma/client/client";
import aclManager from "~/server/internal/acls";
import prisma from "~/server/internal/db/database";
import {
  featuredGamesOrder,
  featuredGamesWhere,
  featuredLineupBody,
  sameLineup,
} from "~/server/internal/store/featured";

export default defineEventHandler(async (event) => {
  if (!(await aclManager.allowSystemACL(event, ["game:update"])))
    throw createError({ statusCode: 403 });

  const body = featuredLineupBody(await readBody(event));
  if (body instanceof ArkErrors)
    throw createError({ statusCode: 400, message: body.summary });

  const { ids, previousIds } = body;
  try {
    return await prisma.$transaction(
      async (tx) => {
        const current = await tx.game.findMany({
          where: featuredGamesWhere,
          orderBy: featuredGamesOrder,
          select: { id: true, featuredPosition: true },
        });
        if (
          !sameLineup(
            current.map(({ id }) => id),
            previousIds,
          )
        ) {
          throw createError({
            statusCode: 409,
            message: "Featured lineup changed",
          });
        }

        const count = ids.length
          ? await tx.game.count({ where: { id: { in: ids }, type: "Game" } })
          : 0;
        if (count !== ids.length) {
          throw createError({
            statusCode: 422,
            message: "A selected game is unavailable",
          });
        }

        await tx.game.updateMany({
          where: { ...featuredGamesWhere, id: { notIn: ids } },
          data: { featured: false, featuredPosition: null },
        });

        const currentPositions = new Map(
          current.map((game) => [game.id, game.featuredPosition]),
        );
        for (const [position, id] of ids.entries()) {
          if (currentPositions.get(id) !== position) {
            await tx.game.update({
              where: { id, type: "Game" },
              data: { featured: true, featuredPosition: position },
            });
          }
        }

        return { ids };
      },
      { isolationLevel: Prisma.TransactionIsolationLevel.Serializable },
    );
  } catch (error) {
    if (
      error instanceof Prisma.PrismaClientKnownRequestError &&
      error.code === "P2034"
    )
      throw createError({
        statusCode: 409,
        message: "Featured lineup changed",
      });
    throw error;
  }
});
