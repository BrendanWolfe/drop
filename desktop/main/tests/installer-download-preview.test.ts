import assert from "node:assert/strict";
import test from "node:test";
import { hasInstallerDiskSpace } from "../utils/installer-download-preview.ts";

test("the installer waits for the preview and every destination volume must fit", () => {
  assert.equal(hasInstallerDiskSpace(), false);
  assert.equal(hasInstallerDiskSpace({ companions: [], disks: [] }), false);
  assert.equal(
    hasInstallerDiskSpace({
      companions: [],
      disks: [
        { mount: "C:\\", required: 4, available: 4 },
        { mount: "D:\\", required: 8, available: 7 },
      ],
    }),
    false,
  );
  assert.equal(
    hasInstallerDiskSpace({
      companions: [],
      disks: [
        { mount: "C:\\", required: 4, available: 4 },
        { mount: "D:\\", required: 8, available: 10 },
      ],
    }),
    true,
  );
});
