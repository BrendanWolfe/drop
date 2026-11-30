import assert from "node:assert/strict";
import test from "node:test";
import type { GameStatus, InstalledType } from "../types.ts";
import {
  libraryMenuItems,
  libraryMenuPosition,
} from "../utils/library-actions.ts";

const flags = {
  local: false,
  installer: false,
  verify: true,
  online: true,
  inLibrary: true,
};
const installed = (type: InstalledType): GameStatus => ({
  type: "Installed",
  install_type: { type },
  version_id: "version",
  install_dir: "folder",
  update_available: false,
});
const menu = (status: GameStatus, overrides: Partial<typeof flags> = {}) =>
  Object.fromEntries(
    libraryMenuItems(status, { ...flags, ...overrides })
      .flat()
      .map(({ id, label }) => [id, label]),
  );

test("normal installs expose actions and library membership independently", () => {
  const actions = menu(installed("Installed" as InstalledType));
  assert.equal(actions.play, "Play");
  assert.equal(actions.folder, "Open game folder");
  assert.equal(actions.verify, "Verify file integrity…");
  assert.equal(actions.manage, "Manage collections…");
  assert.equal(actions["remove-library"], "Remove from library…");
  assert.equal(
    menu(installed("Installed" as InstalledType), { inLibrary: false })[
      "remove-library"
    ],
    undefined,
  );
});

test("installer actions distinguish setup, locate/play, and resuming", () => {
  const setup = menu(installed("SetupRequired" as InstalledType), {
    installer: true,
  });
  assert.equal(setup.play, "Run installer");
  assert.equal(setup.rerun, undefined);
  const complete = menu(installed("Installed" as InstalledType), {
    installer: true,
  });
  assert.equal(complete.play, "Play / locate game");
  assert.equal(complete.rerun, "Run installer again");
  const partial = menu(installed("PartiallyInstalled" as InstalledType), {
    installer: true,
  });
  assert.equal(partial.resume, "Resume download");
  assert.equal(partial.play, undefined);
});

test("running and queued games don't expose launch actions; local and offline menus don't change server membership", () => {
  assert.equal(menu({ type: "Running" }).stop, "Stop");
  assert.equal(menu({ type: "Downloading" }).queue, "View download queue");
  assert.equal(menu({ type: "Running" }).play, undefined);
  const local = menu(installed("Installed" as InstalledType), { local: true });
  assert.equal(local["remove-local"], "Remove local game…");
  assert.equal(local.manage, undefined);
  assert.equal(local["remove-library"], undefined);
  assert.equal(menu({ type: "Remote" }, { online: false }).install, undefined);
  assert.equal(menu({ type: "Remote" }, { online: false }).manage, undefined);
});

test("the context menu is kept inside the window and flips above the pointer", () => {
  assert.deepEqual(libraryMenuPosition(18, 30, 240, 320, 800, 600), {
    left: 18,
    top: 30,
  });
  assert.deepEqual(libraryMenuPosition(798, 575, 240, 320, 800, 600), {
    left: 552,
    top: 255,
  });
  assert.deepEqual(libraryMenuPosition(2, 20, 200, 184, 240, 200), {
    left: 8,
    top: 8,
  });
});
