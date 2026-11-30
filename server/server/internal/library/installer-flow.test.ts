import assert from "node:assert/strict";
import test from "node:test";
import { ArkErrors } from "arktype";
import { InstallerFlow } from "./installer-flow.ts";

test("installer flow accepts a null or omitted launch hint and absent input lists", () => {
  assert.deepEqual(
    InstallerFlow.assert({ launchPath: null, libraryInputs: [] }),
    {
      launchPath: null,
      libraryInputs: [],
      filesystemInputs: [],
    },
  );
  assert.deepEqual(InstallerFlow.assert({}), {
    libraryInputs: [],
    filesystemInputs: [],
  });
  assert.ok(InstallerFlow({ launchPath: 123 }) instanceof ArkErrors);
  assert.ok(
    InstallerFlow({ launchPath: "x".repeat(1025) }) instanceof ArkErrors,
  );
});

test("automatic companion cleanup is explicitly opted in", () => {
  assert.equal(InstallerFlow.assert({}).autoDeleteCompanions, undefined);
  assert.equal(
    InstallerFlow.assert({ autoDeleteCompanions: false }).autoDeleteCompanions,
    false,
  );
  assert.equal(
    InstallerFlow.assert({ autoDeleteCompanions: true }).autoDeleteCompanions,
    true,
  );
  assert.ok(
    InstallerFlow({ autoDeleteCompanions: "true" }) instanceof ArkErrors,
  );
});
