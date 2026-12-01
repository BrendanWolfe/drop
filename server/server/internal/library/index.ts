/**
 * The Library Manager keeps track of games in Drop's library and their various states.
 * It uses path relative to the library, so it can moved without issue
 *
 * It also provides the endpoints with information about unmatched games
 */

import path from "path";
import { realpath } from "node:fs/promises";
import prisma from "../db/database";
import { fuzzy } from "fast-fuzzy";
import type { TaskRunContext } from "../tasks";
import taskHandler from "../tasks";
import notificationSystem from "../notifications";
import { GameNotFoundError, type LibraryProvider } from "./provider";
import { logger } from "../logging";
import type { GameModel } from "~/prisma/client/models";
import { createHash } from "node:crypto";
import type { WorkingLibrarySource } from "~/server/api/v1/admin/library/sources/index.get";
import gameSizeManager from "~/server/internal/gamesize";
import type { ImportVersion } from "~/server/api/v1/admin/import/version/index.post";
import { GameType, type Platform } from "~/prisma/client/enums";
import { castManifest } from "./manifest/utils";
import { Shescape } from "shescape";
import type { Prisma } from "~/prisma/client/client";
import { validateEmulatorProfile } from "./emulator-profile";
import { validateInstallerInputs } from "./installer-library-inputs";
import { normalizeInstallerLaunchPath } from "./installer-input-paths";
import { companionArchiveManifest } from "./manifest/companion-archive";
import {
  companionName,
  configuredCompanionRoots,
  resolveFilesystemCompanions,
} from "./installer-filesystem";
import {
  installerAssetPrefix,
  validateAssetManifest,
} from "./installer-assets";
import { dropletInterface } from "../services/torrential/droplet-interface";
import {
  installerBundlePath,
  removeInstallerBundles,
} from "./installer-bundles";
import {
  resolveInstallerFiles,
  snapshotInstallerFiles,
} from "./installer-files";

export function createGameImportTaskId(libraryId: string, libraryPath: string) {
  return createHash("md5")
    .update(`import:${libraryId}:${libraryPath}`)
    .digest("hex");
}

export function createVersionImportTaskKey(
  gameId: string,
  versionName: string,
) {
  return createHash("md5")
    .update(`import:${gameId}:${versionName}`)
    .digest("hex");
}

export interface EmulatorVersionGuess {
  type: "emulator";
  emulatorId: string;
  icon: string;
  gameName: string;
  versionName: string;
  launchName: string;
  platform: Platform;
}
export interface PlatformVersionGuess {
  platform: Platform;
  type: "platform";
}
export type VersionGuess = {
  filename: string;
  match: number;
} & (PlatformVersionGuess | EmulatorVersionGuess);

export interface UnimportedVersionInformation {
  type: "local" | "depot";
  name: string;
  identifier: string;
}

class LibraryManager {
  private libraries: Map<string, LibraryProvider<unknown>> = new Map();
  private shescape = new Shescape({});

  addLibrary(library: LibraryProvider<unknown>) {
    this.libraries.set(library.id(), library);
  }

  removeLibrary(id: string) {
    this.libraries.delete(id);
  }

  getLibrary(libraryId: string): LibraryProvider<unknown> | undefined {
    return this.libraries.get(libraryId);
  }

  async companionLibraryRoots() {
    const libraries = await prisma.library.findMany({
      select: { options: true },
    });
    return (
      await Promise.all(
        libraries.map(async ({ options }) => {
          const base = (options as { baseDir?: string }).baseDir;
          if (!base) return [];
          return [
            path.resolve(base),
            await realpath(base).catch((error) => {
              if (error.code === "ENOENT") return path.resolve(base);
              throw error;
            }),
          ];
        }),
      )
    ).flat();
  }

  async fetchLibraries(): Promise<WorkingLibrarySource[]> {
    const libraries = await prisma.library.findMany({});

    const libraryWithMetadata = libraries.map(async (library) => {
      const theLibrary = this.libraries.get(library.id);
      const working = this.libraries.has(library.id);
      return {
        ...library,
        working,
        fsStats: working ? theLibrary?.fsStats() : undefined,
      };
    });
    return await Promise.all(libraryWithMetadata);
  }

  async fetchGamesByLibrary() {
    const results: { [key: string]: { [key: string]: GameModel } } = {};
    const games = await prisma.game.findMany({});
    for (const game of games) {
      const libraryId = game.libraryId!;
      const libraryPath = game.libraryPath!;

      results[libraryId] ??= {};
      results[libraryId][libraryPath] = game;
    }

    return results;
  }

  async fetchUnimportedGames() {
    const unimportedGames: { [key: string]: string[] } = {};
    const instanceGames = await this.fetchGamesByLibrary();

    for (const [id, library] of this.libraries.entries()) {
      const providerGames = await library.listGames();
      const providerUnimportedGames = providerGames.filter(
        (libraryPath) =>
          !instanceGames[id]?.[libraryPath] &&
          !taskHandler.hasTaskKey(createGameImportTaskId(id, libraryPath)),
      );
      unimportedGames[id] = providerUnimportedGames;
    }

    return unimportedGames;
  }

  async fetchUnimportedGameVersions(
    libraryId: string,
    libraryPath: string,
    noFetchParams?: {
      gameId: string;
      versions: string[];
      depotVersions: { id: string; versionName: string }[];
    },
  ): Promise<UnimportedVersionInformation[] | undefined> {
    const provider = this.libraries.get(libraryId);
    if (!provider) return undefined;
    let params = noFetchParams;
    if (!params) {
      const game = await prisma.game.findUnique({
        where: {
          libraryKey: {
            libraryId,
            libraryPath,
          },
        },
        select: {
          id: true,
          versions: {
            select: {
              versionPath: true,
            },
          },
        },
      });
      if (!game) return undefined;
      const depotVersions = await prisma.unimportedGameVersion.findMany({
        where: {
          gameId: game.id,
        },
        select: {
          versionName: true,
          id: true,
        },
      });

      params = {
        gameId: game.id,
        versions: game.versions
          .map((v) => v.versionPath)
          .filter((v) => v !== null),
        depotVersions: depotVersions,
      };
    }

    try {
      const versions = await provider.listVersions(
        libraryPath,
        params.versions,
      );
      const unimportedVersions = versions
        .filter(
          (e) =>
            params.versions.findIndex((v) => v == e) == -1 &&
            !taskHandler.hasTaskKey(
              createVersionImportTaskKey(params.gameId, e),
            ),
        )
        .map(
          (v) =>
            ({
              type: "local",
              name: v,
              identifier: v,
            }) satisfies UnimportedVersionInformation,
        );
      const mappedDepotVersions = params.depotVersions.map(
        (v) =>
          ({
            type: "depot",
            name: v.versionName,
            identifier: v.id,
          }) satisfies UnimportedVersionInformation,
      );
      return [...unimportedVersions, ...mappedDepotVersions];
    } catch (e) {
      if (e instanceof GameNotFoundError) {
        logger.warn(e);
        return undefined;
      }
      throw e;
    }
  }

  async fetchGamesWithStatus(
    where: Partial<Omit<Prisma.GameFindManyArgs, "include">>,
  ) {
    const games = await prisma.game.findMany({
      ...where,
      include: {
        library: true,
        versions: {
          select: {
            versionPath: true,
          },
        },
        unimportedGameVersions: {
          select: {
            id: true,
            versionName: true,
          },
        },
      },
    });

    return await Promise.all(
      games.map(async (e) => {
        const unimportedVersions = await this.fetchUnimportedGameVersions(
          e.libraryId ?? "",
          e.libraryPath,
          {
            gameId: e.id,
            versions: e.versions
              .map((v) => v.versionPath)
              .filter((v) => v !== null),
            depotVersions: e.unimportedGameVersions,
          },
        );
        return {
          game: e,
          status: unimportedVersions
            ? {
                noVersions: e.versions.length == 0,
                unimportedVersions: unimportedVersions,
              }
            : ("offline" as const),
        };
      }),
    );
  }

  /**
   * Fetches recommendations and extra data about the version. Doesn't actually check if it's been imported.
   * @param gameId
   * @param versionIdentifier
   * @returns
   */
  async fetchUnimportedVersionInformation(
    gameId: string,
    versionIdentifier: Omit<UnimportedVersionInformation, "name">,
  ) {
    const game = await prisma.game.findUnique({
      where: { id: gameId },
      select: { libraryPath: true, libraryId: true, mName: true },
    });
    if (!game || !game.libraryId) return undefined;

    const library = this.libraries.get(game.libraryId);
    if (!library) return undefined;

    const fileExts: { [key in Platform]: string[] } = {
      Linux: [
        // Ext for Unity games
        ".x86_64",
        // Shell scripts
        ".sh",
        // No extension is common for Linux binaries
        "",
        // AppImages
        ".appimage",
      ],
      Windows: [".exe", ".bat"],
      macOS: [
        // App files
        ".app",
      ],
    };

    const emulators = await prisma.launchConfiguration.findMany({
      where: {
        emulatorSuggestions: {
          isEmpty: false,
        },
        gameVersion: {
          game: {
            type: GameType.Emulator,
          },
        },
      },
      select: {
        emulatorSuggestions: true,
        gameVersion: {
          select: {
            game: {
              select: {
                mIconObjectId: true,
                mName: true,
              },
            },
            displayName: true,
            versionPath: true,
          },
        },
        name: true,
        launchId: true,
        platform: true,
      },
    });

    const options: Array<VersionGuess> = [];

    let files;
    if (versionIdentifier.type === "local") {
      files = await library.versionReaddir(
        game.libraryPath,
        versionIdentifier.identifier,
      );
    } else if (versionIdentifier.type === "depot") {
      const unimported = await prisma.unimportedGameVersion.findUnique({
        where: {
          id: versionIdentifier.identifier,
        },
        select: {
          fileList: true,
        },
      });
      if (!unimported) return undefined;
      files = unimported.fileList;
    } else {
      return undefined;
    }

    for (const filename of files) {
      const basename = path.basename(filename);
      const dotLocation = filename.lastIndexOf(".");
      const ext =
        dotLocation == -1 ? "" : filename.slice(dotLocation).toLowerCase();
      for (const [platform, checkExts] of Object.entries(fileExts)) {
        for (const checkExt of checkExts) {
          if (checkExt != ext) continue;
          const fuzzyValue = fuzzy(basename, game.mName);
          options.push({
            type: "platform",
            filename: this.shescape.escape(filename),
            platform: platform as Platform,
            match: fuzzyValue,
          });
        }
      }
      for (const emulator of emulators) {
        for (const suggestion of emulator.emulatorSuggestions) {
          if (suggestion != ext) continue;
          const fuzzyValue = fuzzy(basename, game.mName);
          options.push({
            type: "emulator",
            filename: this.shescape.escape(filename),
            match: fuzzyValue,
            emulatorId: emulator.launchId,

            icon: emulator.gameVersion.game.mIconObjectId,
            gameName: emulator.gameVersion.game.mName,
            versionName: (emulator.gameVersion.displayName ??
              emulator.gameVersion.versionPath)!,
            launchName: emulator.name,
            platform: emulator.platform,
          });
        }
      }
    }

    const sortedOptions = options.sort((a, b) => b.match - a.match);

    return sortedOptions;
  }

  // Checks are done in least to most expensive order
  async checkUnimportedGamePath(libraryId: string, libraryPath: string) {
    const hasGame =
      (await prisma.game.count({
        where: { libraryId, libraryPath },
      })) > 0;
    if (hasGame) return false;

    return true;
  }

  /*
  Game creation happens in metadata, because it's primarily a metadata object

  async createGame(libraryId: string, libraryPath: string, game: Omit<Game, "libraryId" | "libraryPath">) {

  }
  */

  async importVersion(
    gameId: string,
    version: UnimportedVersionInformation,
    metadata: typeof ImportVersion.infer,
    parentTask?: TaskRunContext,
  ) {
    const taskKey = createVersionImportTaskKey(gameId, version.identifier);

    if (
      metadata.archiveDownload &&
      (metadata.delta || version.type !== "local")
    )
      throw createError({
        statusCode: 400,
        message:
          "Archive downloads require a local, complete single-file archive, not an update or uploaded depot.",
      });

    if (metadata.delta) {
      const base = await prisma.gameVersion.findFirst({
        where: { gameId, delta: false },
        orderBy: { versionIndex: "desc" },
        select: { dropletManifest: true, installerBundleId: true },
      });
      if (base?.installerBundleId)
        throw createError({
          statusCode: 400,
          message:
            "Installer packages cannot be used as a base for delta updates.",
        });
      if (base && castManifest(base.dropletManifest).version === "archive-v1")
        throw createError({
          statusCode: 400,
          message:
            "Archive installations cannot be used as a base for delta updates. Import a complete version instead.",
        });
      for (const platformObject of [
        ...metadata.launches,
        ...metadata.setups,
      ].filter(
        (v, i, a) => a.findIndex((k) => k.platform === v.platform) == i,
      )) {
        const validOverlayVersions = await prisma.gameVersion.count({
          where: {
            gameId: metadata.id,
            delta: false,
            OR: [
              { launches: { some: { platform: platformObject.platform } } },
              {
                setups: { some: { platform: platformObject.platform } },
              },
            ],
          },
        });
        if (validOverlayVersions == 0)
          throw createError({
            statusCode: 400,
            message: `Update mode requires a pre-existing version for platform: ${platformObject.platform}`,
          });
      }
    }

    if (metadata.onlySetup) {
      if (metadata.setups.length == 0 && !metadata.installerPackage)
        throw createError({
          statusCode: 400,
          message: 'Setup required in "setup mode".',
        });
    } else {
      if (metadata.launches.length == 0)
        throw createError({
          statusCode: 400,
          message: "Launch executable is required.",
        });
    }

    const game = await prisma.game.findUnique({
      where: { id: gameId },
      select: {
        mName: true,
        libraryId: true,
        libraryPath: true,
        type: true,
        isEmulated: true,
      },
    });
    if (!game || !game.libraryId) return undefined;

    const installer = metadata.installerPackage;
    const flow = metadata.installerFlow;
    const locateAfterSetup = !!(installer || flow);
    const classification = metadata.installerClassification;
    if (classification && (!locateAfterSetup || game.type !== GameType.Game))
      throw createError({
        statusCode: 400,
        message: "Only installer versions can have an installer type.",
      });
    const recompConsoleTypeId = classification?.recompConsoleTypeId;
    if (
      recompConsoleTypeId &&
      !(await prisma.consoleType.findUnique({
        where: { id: recompConsoleTypeId },
        select: { id: true },
      }))
    )
      throw createError({
        statusCode: 400,
        message: "Original console not found.",
      });
    if (
      flow &&
      (!metadata.onlySetup ||
        metadata.delta ||
        game.type !== GameType.Game ||
        metadata.launches.length)
    )
      throw createError({
        statusCode: 400,
        message:
          "Installer mode requires a complete game version in Setup mode.",
      });
    if (game.isEmulated && metadata.onlySetup && !locateAfterSetup)
      throw createError({
        statusCode: 400,
        message: "Use installer mode for an emulated Setup version.",
      });
    if (game.type === GameType.Emulator && metadata.onlySetup)
      throw createError({
        statusCode: 400,
        message:
          "Emulators must be portable programs, not setup-only packages.",
      });
    const setups = installer
      ? [{ ...installer, launch: installer.executable }]
      : metadata.setups;
    if (
      locateAfterSetup &&
      new Set(setups.map(({ platform }) => platform)).size !== setups.length
    )
      throw createError({
        statusCode: 400,
        message: "Choose one installer command per platform.",
      });
    const emulatedInstaller =
      locateAfterSetup &&
      (game.isEmulated || setups.some(({ emulatorId }) => !!emulatorId));
    for (const setup of setups) {
      if (!setup.launch.trim() || (setup.emulatorId && !locateAfterSetup))
        throw createError({
          statusCode: 400,
          message:
            "Provide a setup command. Setup emulator bindings are only used with installer mode.",
        });
      if (emulatedInstaller && !setup.emulatorId)
        throw createError({
          statusCode: 400,
          message:
            "Choose the emulator used to play each installed game build.",
        });
    }
    for (const launch of [...metadata.launches, ...setups]) {
      if (!launch.launch.trim())
        throw createError({
          statusCode: 400,
          message:
            "Launch paths cannot be empty. Use . for a UI-first game folder.",
        });
      if (
        game.isEmulated &&
        !metadata.onlySetup &&
        metadata.launches.some((item) => item === launch) &&
        !launch.emulatorId
      )
        throw createError({
          statusCode: 400,
          message: "Select an emulator version for every emulated game launch.",
        });
      const profile = metadata.launches.find(
        (item) => item === launch,
      )?.emulatorProfile;
      if (profile) {
        if (game.type !== GameType.Emulator)
          throw createError({
            statusCode: 400,
            message: "Only emulators can define emulator profiles.",
          });
        const error = validateEmulatorProfile(profile, launch.launch);
        if (error) throw createError({ statusCode: 400, message: error });
      }
      if (launch.emulatorId) {
        const emulator = await prisma.launchConfiguration.findUnique({
          where: { launchId: launch.emulatorId },
          include: { gameVersion: { include: { game: true } } },
        });
        if (
          game.type !== GameType.Game ||
          !emulator ||
          emulator.gameVersion.game.type !== GameType.Emulator ||
          emulator.gameVersion.onlySetup ||
          emulator.platform !== launch.platform ||
          (setups.some((item) => item === launch) &&
            launch.platform === "Windows" &&
            launch.protonCompatible &&
            !emulator.protonCompatible)
        )
          throw createError({
            statusCode: 400,
            message: "Select a portable emulator launch for the same platform.",
          });
      }
    }

    if (game.type === GameType.Dependency && !metadata.onlySetup)
      throw createError({
        statusCode: 400,
        message: "Dependencies can only be in setup-only mode.",
      });

    const library = this.libraries.get(game.libraryId);
    if (!library) return undefined;

    let installerFiles:
      | Awaited<ReturnType<typeof resolveInstallerFiles>>
      | undefined;
    let installerCommand: string | undefined;
    let installerLaunchPath: string | undefined;
    let installerLibraryInputs:
      | Awaited<ReturnType<typeof validateInstallerInputs>>
      | undefined;
    const filesystemInputs = flow?.filesystemInputs ?? [];
    const libraryInputs = [
      ...(installer?.libraryInputs ?? []),
      ...(flow?.libraryInputs ?? []),
    ];
    if (filesystemInputs.length + libraryInputs.length > 24)
      throw createError({
        statusCode: 400,
        message: "Choose at most 24 companion files or folders.",
      });
    if (installer) {
      if (
        !metadata.onlySetup ||
        metadata.delta ||
        metadata.archiveDownload ||
        version.type !== "local" ||
        game.type !== GameType.Game ||
        metadata.setups.length ||
        metadata.launches.length
      )
        throw createError({
          statusCode: 400,
          message:
            "Select an installer package for a complete game in Setup mode.",
        });
      try {
        installerLaunchPath = normalizeInstallerLaunchPath(
          installer.launchPath ?? "",
        );
        installerFiles = await resolveInstallerFiles(library.filesystemRoot(), [
          installer.executable,
          ...installer.files,
        ]);
        installerCommand = this.shescape.escape(`./${installerFiles[0]!.name}`);
      } catch (cause) {
        throw createError({
          statusCode: 400,
          message:
            cause instanceof Error && !("code" in cause)
              ? cause.message
              : "One or more installer files are no longer available.",
        });
      }
    }
    const resolveFilesystemInputs = async () => {
      if (!filesystemInputs.length) return [];
      const roots = configuredCompanionRoots();
      const libraries = await this.companionLibraryRoots();
      return resolveFilesystemCompanions(
        filesystemInputs,
        roots,
        libraries,
        (source) => dropletInterface.listFiles(source, true),
        (flow?.libraryInputs ?? []).map(({ name }) => companionName(name)),
      );
    };
    if (locateAfterSetup) {
      try {
        installerLaunchPath = normalizeInstallerLaunchPath(
          flow?.launchPath ?? installer?.launchPath ?? "",
        );
        const names = (flow?.libraryInputs ?? []).map(({ name }) =>
          companionName(name).toLowerCase(),
        );
        if (new Set(names).size !== names.length)
          throw new Error("Choose distinct companion names.");
        await resolveFilesystemInputs();
      } catch (cause) {
        throw createError({
          statusCode: 400,
          message:
            cause instanceof Error && !("code" in cause)
              ? cause.message
              : "One or more companion paths are not available.",
        });
      }
      installerLibraryInputs = await validateInstallerInputs(
        gameId,
        libraryInputs,
        this.listInstallerArchive.bind(this),
      );
    }

    const unimportedVersion =
      version.type === "depot"
        ? await prisma.unimportedGameVersion.findUnique({
            where: { id: version.identifier },
          })
        : undefined;

    if (version.type === "depot" && unimportedVersion?.gameId !== gameId)
      throw createError({
        statusCode: 400,
        message: "Uploaded version does not belong to this game.",
      });

    return await taskHandler.create(
      {
        key: taskKey,
        taskGroup: "import:version",
        name: `Importing version ${version.name} for ${game.mName}`,
        acls: ["system:import:version:read"],
        async run({ progress, logger }) {
          let versionPath: string | null = null;
          let manifest;
          let fileList;
          let installerBundleId: string | null = null;
          try {
            const indexedAssets = [];
            const filesystem = await resolveFilesystemInputs();
            const steps = filesystem.length + 1;

            if (installerFiles) {
              installerBundleId = crypto.randomUUID();
              versionPath = version.identifier;
              const directory = installerBundlePath(installerBundleId);
              logger.info("Copying selected installer files");
              try {
                const currentFiles = await resolveInstallerFiles(
                  library.filesystemRoot(),
                  [installer!.executable, ...installer!.files],
                );
                await snapshotInstallerFiles(directory, currentFiles);
                manifest = await dropletInterface.generateDropletManifest(
                  directory,
                  (value) => progress((value * 0.9) / steps),
                  (value) => logger.info(value),
                );
                fileList = currentFiles.map(({ name }) => name);
              } catch (cause) {
                await removeInstallerBundles([{ installerBundleId }]);
                throw cause;
              }
            } else if (version.type === "local") {
              versionPath = version.identifier;
              // First, create the manifest via droplet.
              // This takes up 90% of our progress, so we wrap it in a *0.9

              manifest = await library.generateDropletManifest(
                game.libraryPath,
                versionPath,
                (value) => {
                  progress((value * 0.9) / steps);
                },
                (value) => {
                  logger.info(value);
                },
                metadata.archiveDownload,
              );
              if (metadata.archiveDownload) {
                const parsed = castManifest(manifest);
                if (parsed.version !== "archive-v1" || !parsed.archive)
                  throw new Error(
                    "The depot does not support archive downloads. Update Torrential and retry.",
                  );
                fileList = [".drop-archive"];
              } else {
                // The manifest already describes every downloadable file;
                // don't enumerate a network archive a second time.
                fileList = Array.from(
                  new Set(
                    Object.values(castManifest(manifest).chunks).flatMap(
                      (chunk) => chunk.files.map((file) => file.filename),
                    ),
                  ),
                );
              }
              logger.info("Created manifest successfully!");
            } else if (version.type === "depot" && unimportedVersion) {
              manifest = castManifest(unimportedVersion.manifest);
              fileList = unimportedVersion.fileList;
              progress(90 / steps);
            } else {
              throw "Could not find or create manifest for this version.";
            }

            for (const [index, asset] of filesystem.entries()) {
              logger.info(`Indexing companion: ${asset.name}`);
              const existing = await prisma.installerAsset.findFirst({
                where: { filesystemKey: asset.key },
                select: { manifest: true },
              });
              const raw =
                existing?.manifest ??
                (await dropletInterface.generateDropletManifest(
                  asset.backend,
                  (value) =>
                    progress((((index + 1) * 100 + value) * 0.9) / steps),
                  (value) => logger.info(value),
                  false,
                  asset.targets,
                ));
              validateAssetManifest(raw, asset.targets);
              indexedAssets.push({
                id: installerAssetPrefix + crypto.randomUUID(),
                name: asset.name,
                sourcePath: asset.source,
                targetPath: asset.name,
                filesystemKind: asset.kind,
                filesystemKey: asset.key,
                filesystemEntry: asset.archiveEntry,
                copyPaths: asset.copyPaths.length ? asset.copyPaths : undefined,
                manifest: raw,
              });
            }
            for (const input of installerLibraryInputs ?? []) {
              const source = await prisma.gameVersion.findUniqueOrThrow({
                where: { versionId: input.versionId },
                select: { fileList: true },
              });
              if (
                source.fileList.length === 1 &&
                source.fileList[0] === ".drop-archive"
              )
                await companionArchiveManifest(input.gameId, input.versionId);
            }

            const largestIndex = await prisma.gameVersion
              .findFirst({
                where: { gameId: gameId },
                orderBy: {
                  versionIndex: "desc",
                },
                select: {
                  versionIndex: true,
                },
              })
              .catch(async (cause) => {
                await removeInstallerBundles([{ installerBundleId }]);
                throw cause;
              });
            const currentIndex = largestIndex
              ? largestIndex.versionIndex + 1
              : 0;

            // Then, create the database object
            const newVersion = await prisma.gameVersion
              .create({
                data: {
                  game: {
                    connect: {
                      id: gameId,
                    },
                  },

                  displayName: metadata.displayName ?? null,

                  versionPath,
                  dropletManifest: manifest,
                  fileList,
                  versionIndex: currentIndex,
                  delta: metadata.delta,

                  onlySetup: metadata.onlySetup,
                  locateAfterSetup:
                    !!flow || setups.some(({ emulatorId }) => !!emulatorId),
                  installerKind: classification?.installerKind,
                  recompConsoleType: recompConsoleTypeId
                    ? { connect: { id: recompConsoleTypeId } }
                    : undefined,
                  autoDeleteInstallerCompanions:
                    flow?.autoDeleteCompanions ??
                    installer?.autoDeleteCompanions ??
                    false,
                  installerBundleId,
                  installerLibraryInputs,
                  installerLaunchPath,
                  installerAssets: indexedAssets.length
                    ? { create: indexedAssets }
                    : undefined,
                  setups: {
                    createMany: {
                      data:
                        installer && installerCommand
                          ? [
                              {
                                command: installerCommand,
                                platform: installer.platform,
                                emulatorId: installer.emulatorId,
                                protonCompatible:
                                  installer.platform === "Windows" &&
                                  !!installer.protonCompatible,
                              },
                            ]
                          : metadata.setups.map((v) => ({
                              command: v.launch,
                              platform: v.platform,
                              emulatorId: v.emulatorId,
                              protonCompatible:
                                v.platform === "Windows" &&
                                !!v.protonCompatible,
                            })),
                    },
                  },

                  launches: {
                    createMany: !metadata.onlySetup
                      ? {
                          data: metadata.launches.map((v) => ({
                            name: v.name,
                            command: v.launch,
                            platform: v.platform,
                            protonCompatible:
                              v.platform === "Windows" && !!v.protonCompatible,
                            ...(v.emulatorId && game.type === "Game"
                              ? {
                                  emulatorId: v.emulatorId,
                                }
                              : undefined),
                            emulatorSuggestions:
                              game.type === "Emulator"
                                ? (v.suggestions ?? [])
                                : [],
                            ...(v.emulatorProfile
                              ? { emulatorProfile: v.emulatorProfile }
                              : {}),
                          })),
                        }
                      : { data: [] },
                  },
                },
              })
              .catch(async (cause) => {
                await removeInstallerBundles([{ installerBundleId }]);
                throw cause;
              });
            logger.info("Successfully created version!");

            notificationSystem.systemPush({
              nonce: `version-create-${gameId}-${version}`,
              title: `'${game.mName}' ('${version.name}') finished importing.`,
              description: `Drop finished importing version ${version.name} for ${game.mName}.`,
              actions: [`View|/admin/library/${gameId}`],
              acls: ["system:import:version:read"],
            });

            // Pre-cache sizes (full versions do not need a download manifest).
            try {
              await gameSizeManager.getVersionSize(newVersion.versionId);
            } catch (e) {
              logger.warn(`Failed to pre-cache game size and manifest: ${e}`);
            }

            if (version.type === "depot") {
              // SAFETY: we can only reach this if the type is depot and identifier is valid
              // eslint-disable-next-line drop/no-prisma-delete
              await prisma.unimportedGameVersion.delete({
                where: {
                  id: version.identifier,
                },
              });
            }
            progress(100);
          } catch (cause) {
            // After the database commit the bundle is owned by the version.
            if (
              installerBundleId &&
              !(await prisma.gameVersion.count({
                where: { installerBundleId },
              }))
            )
              await removeInstallerBundles([{ installerBundleId }]);
            throw cause;
          }
        },
      },
      parentTask,
    );
  }

  async peekFile(
    libraryId: string,
    game: string,
    version: string,
    filename: string,
  ) {
    const library = this.libraries.get(libraryId);
    if (!library) return undefined;
    return await library.peekFile(game, version, filename);
  }

  async listInstallerArchive(libraryId: string, game: string, version: string) {
    const library = this.libraries.get(libraryId);
    if (!library) return [];
    return library.versionReaddir(game, version);
  }

  async indexCompanionArchive(
    libraryId: string,
    game: string,
    version: string,
  ) {
    const library = this.libraries.get(libraryId);
    if (!library)
      throw createError({
        statusCode: 404,
        message: "Source library not found.",
      });
    return library.generateDropletManifest(
      game,
      version,
      () => {},
      () => {},
    );
  }

  async deleteGameVersion(gameId: string, version: string) {
    if (
      (await prisma.launchConfiguration.count({
        where: { emulator: { versionId: version, gameVersion: { gameId } } },
      })) ||
      (await prisma.setupConfiguration.count({
        where: { emulator: { versionId: version, gameVersion: { gameId } } },
      }))
    )
      throw createError({
        statusCode: 409,
        message:
          "This emulator version is required by game launches. Remove those versions before deleting it.",
      });
    const where = { gameId, versionId: version };
    const [bundles] = await prisma.$transaction([
      prisma.gameVersion.findMany({
        where,
        select: { installerBundleId: true },
      }),
      prisma.gameVersion.deleteMany({ where }),
    ]);
    await removeInstallerBundles(bundles);
  }

  async deleteGame(gameId: string) {
    if (
      (await prisma.launchConfiguration.count({
        where: { emulator: { gameVersion: { gameId } } },
      })) ||
      (await prisma.setupConfiguration.count({
        where: { emulator: { gameVersion: { gameId } } },
      }))
    )
      throw createError({
        statusCode: 409,
        message:
          "This emulator is required by game launches. Remove those versions before deleting it.",
      });
    const [bundles] = await prisma.$transaction([
      prisma.gameVersion.findMany({
        where: { gameId },
        select: { installerBundleId: true },
      }),
      prisma.game.deleteMany({ where: { id: gameId } }),
    ]);
    await removeInstallerBundles(bundles);
    // Delete all game versions that depended on this game
    await prisma.gameVersion.deleteMany({
      where: {
        launches: {
          some: {
            emulator: {
              gameVersion: {
                gameId,
              },
            },
          },
        },
      },
    });
  }
}

export const libraryManager = new LibraryManager();
export default libraryManager;
