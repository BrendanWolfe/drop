export type InstallerDownloadPreview = {
  companions: {
    name: string;
    source: string | null;
    size: number;
    status: {
      type: "ready" | "downloadNeeded" | "missing" | "wrongVersion" | "busy";
    };
  }[];
  disks: { mount: string; required: number; available: number }[];
};

export function hasInstallerDiskSpace(preview?: InstallerDownloadPreview) {
  return (
    !!preview?.disks.length &&
    preview.disks.every((disk) => disk.required <= disk.available)
  );
}
