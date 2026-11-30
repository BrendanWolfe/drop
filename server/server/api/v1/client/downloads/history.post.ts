import { ArkErrors } from "arktype";
import { defineClientEventHandler } from "~/server/internal/clients/event-handler";
import prisma from "~/server/internal/db/database";
import { recordDownloadActivity } from "~/server/internal/activity/history";
import { resolveDownloadTitles } from "~/server/internal/downloads/resolve-titles";
import {
  DownloadActivityBody,
  validTimestamp,
} from "~/server/internal/activity/validation";

export default defineClientEventHandler(
  async (h3, { fetchClient, fetchUser }) => {
    const body = DownloadActivityBody(await readBody(h3));
    if (body instanceof ArkErrors)
      throw createError({ statusCode: 400, message: body.summary });
    if (
      !validTimestamp(body.occurredAt) ||
      ![body.bytesDownloaded, body.bytesTotal].every(Number.isSafeInteger)
    )
      throw createError({
        statusCode: 400,
        message: "Invalid download activity",
      });
    const [client, user] = await Promise.all([fetchClient(), fetchUser()]);
    const title = (await resolveDownloadTitles([body]))(body);
    const previous =
      title === undefined
        ? await prisma.downloadHistory.findUnique({
            where: {
              clientId_sessionId: {
                clientId: client.id,
                sessionId: body.sessionId,
              },
            },
            select: { gameId: true, versionId: true, gameTitle: true },
          })
        : null;
    if (
      title === undefined &&
      (previous?.gameId !== body.gameId ||
        previous.versionId !== body.versionId)
    )
      throw createError({ statusCode: 404 });
    await prisma.$transaction((tx) =>
      recordDownloadActivity(
        tx.downloadHistory,
        {
          clientId: client.id,
          userId: user.id,
          userName: user.displayName || user.username,
          deviceName: client.name,
          gameTitle: title ?? previous!.gameTitle,
        },
        body,
      ),
    );
    return { ok: true };
  },
);
