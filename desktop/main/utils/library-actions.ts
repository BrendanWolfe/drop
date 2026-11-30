import type { GameStatus } from "../types.ts";

export type LibraryAction =
  | "play"
  | "stop"
  | "install"
  | "resume"
  | "update"
  | "options"
  | "folder"
  | "verify"
  | "rerun"
  | "remove-local";
export type LibraryMenuAction =
  | LibraryAction
  | "details"
  | "queue"
  | "manage"
  | "remove-library";
export type LibraryMenuItem = {
  id: LibraryMenuAction;
  label: string;
  danger?: boolean;
};

export function libraryMenuItems(
  status: GameStatus,
  flags: {
    local: boolean;
    installer: boolean;
    verify: boolean;
    online: boolean;
    inLibrary: boolean;
  },
): LibraryMenuItem[][] {
  const primary: LibraryMenuItem[] = [
    { id: "details", label: "Open game details" },
  ];
  const manage: LibraryMenuItem[] = [];
  if (status.type === "Running") {
    primary.push({ id: "stop", label: "Stop" });
  } else if (status.type === "Installed") {
    if (status.install_type.type === "PartiallyInstalled") {
      if (!flags.local)
        primary.push(
          status.install_type.companion_only
            ? { id: "update", label: "Update…" }
            : { id: "resume", label: "Resume download" },
        );
    } else {
      primary.push({
        id: "play",
        label:
          status.install_type.type === "SetupRequired"
            ? flags.installer
              ? "Run installer"
              : "Run setup"
            : flags.installer
              ? "Play / locate game"
              : "Play",
      });
      if (flags.installer && status.install_type.type === "Installed")
        manage.push({ id: "rerun", label: "Run installer again" });
      manage.push({
        id: "options",
        label: flags.local ? "Edit game…" : "Options…",
      });
    }
    manage.push({
      id: "folder",
      label: flags.installer
        ? "Open game or installer folder"
        : "Open game folder",
    });
    if (!flags.local) {
      if (flags.online)
        manage.push({ id: "install", label: "Change version…" });
      if (flags.verify && status.install_type.type !== "PartiallyInstalled")
        manage.push({ id: "verify", label: "Verify file integrity…" });
    }
  } else if (status.type === "Remote" && !flags.local && flags.online) {
    primary.push({ id: "install", label: "Install…" });
  } else if (
    ["Queued", "Downloading", "Validating", "Extracting", "Updating"].includes(
      status.type,
    )
  ) {
    primary.push({ id: "queue", label: "View download queue" });
  }

  const membership: LibraryMenuItem[] = [];
  if (
    flags.local &&
    ![
      "Running",
      "Queued",
      "Downloading",
      "Validating",
      "Extracting",
      "Updating",
      "Uninstalling",
    ].includes(status.type)
  ) {
    membership.push({
      id: "remove-local",
      label: "Remove local game…",
      danger: true,
    });
  } else if (!flags.local && flags.online) {
    membership.push({ id: "manage", label: "Manage collections…" });
    if (flags.inLibrary)
      membership.push({
        id: "remove-library",
        label: "Remove from library…",
        danger: true,
      });
  }
  return [primary, manage, membership].filter((group) => group.length > 0);
}

export function libraryMenuPosition(
  x: number,
  y: number,
  width: number,
  height: number,
  viewportWidth: number,
  viewportHeight: number,
) {
  const margin = 8;
  return {
    left: Math.max(margin, Math.min(x, viewportWidth - width - margin)),
    top: Math.max(
      margin,
      y + height + margin <= viewportHeight
        ? y
        : Math.min(y - height, viewportHeight - height - margin),
    ),
  };
}
