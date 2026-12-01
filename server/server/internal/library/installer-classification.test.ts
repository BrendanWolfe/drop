import assert from "node:assert/strict";
import test from "node:test";
import { ArkErrors } from "arktype";
import { InstallerClassification } from "./installer-classification.ts";

const consoleId = "0150e859-081c-4613-a22c-f2e5eb8b2c80";

test("installer and recomp labels support an optional console only for a recomp", () => {
  for (const options of [
    { installerKind: "Installer" },
    { installerKind: "Installer", recompConsoleTypeId: null },
    { installerKind: "Recomp" },
    { installerKind: "Recomp", recompConsoleTypeId: null },
    { installerKind: "Recomp", recompConsoleTypeId: consoleId },
  ])
    assert.deepEqual(InstallerClassification.assert(options), options);
  for (const options of [
    { installerKind: "Installer", recompConsoleTypeId: consoleId },
    { installerKind: "Recomp", recompConsoleTypeId: "PS2" },
    { installerKind: "Unknown" },
    { recompConsoleTypeId: consoleId },
  ])
    assert.ok(InstallerClassification(options) instanceof ArkErrors);
});
