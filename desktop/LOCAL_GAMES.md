# Local games, archive downloads, and download monitoring

## Desktop

Use **Library → Add game** to select an existing executable/script or paste a
direct archive download URL. Local games stay on this device and work offline
after the normal Drop client setup. No standalone/no-server setup mode is added.

Existing folders are never copied or deleted by Drop. Set the launch file,
arguments, game folder, working directory, and target platform separately.
Windows games can use the existing Proton support on Linux. Use **Launch
settings** for compatibility/handler overrides. Local playtime stays local;
server updates and cloud saves are not offered.

The first local game enables a new desktop database format tag to prevent older
clients from treating imported folders as orphaned server installations. Do not
downgrade a desktop client with local games without first backing up its
`drop.db`; older clients cannot read this format. Old database files migrate
automatically when opening the updated client.

Archive downloads support ZIP, 7z, RAR4, RAR5 (including solid archives), tar,
tar.gz, tar.bz2, and tar.xz through libarchive. Use direct HTTP/HTTPS file links,
not a host's web download page. Password-protected archives, multipart downloads,
and archive links/special files are not supported. Files extract directly into a
new Drop-owned game folder, without a staging directory. Nothing executes until
you choose a launcher and press Play.

Downloads share Drop's queue and speed limit. An interrupted job remains in the
local library; choose **Resume download** or **Retry extraction**. Byte-range
resume requires an ETag or Last-Modified validator and a cooperating host;
otherwise Drop restarts the transfer. Failed extractions keep the completed
archive for retry; successful extraction removes the cached archive.

Removing a downloaded game keeps its installed files unless you explicitly
select the delete-files checkbox. Deletion requires the folder's ownership
marker. Removing an existing-folder import can never delete its files.

External HTTP requests use a separate client with no Drop authorization tokens,
client certificates, cookies, or proxy-auth/custom headers. Those credentials
are not inherited on redirects, even if the URL points to the Drop server.
Signed download URLs are stored locally to support resume, not sent as admin
telemetry or included in network error logs.

## Installer versions

Import the installer EXE or release ZIP as a normal game version, turn on
**Setup mode** and **Locate the game after setup**, and choose the setup command.
Archive downloads are fine for the installer ZIP. **Package selected installer
files** is optional for hand-picked loose files. Put support DLLs and tools in
the installer, not in the companion list. Existing loose-file bundles stay as-is.

**Add server path** is for content outside the catalogue. Set
`DROP_INSTALLER_COMPANION_ROOTS=/companions:/other-companions` on the server
(colon-separated on Linux) and mount those roots read-only at identical paths
for Drop Server and Torrential. Only point this at payload directories, never
secrets or a whole filesystem. Paths in, or containing, a game library aren't
allowed. For a ZIP, choose **Keep ZIP unchanged** if the installer accepts the
archive directly. Drop downloads the original `.zip` as one file without opening
it. To unpack it instead, choose **Extract one file** and enter its ZIP-relative
path, or choose **Extract a folder or the whole ZIP** and leave the path empty
for the whole archive. For `Bloodborne.zip` with a `CUSA03173` wrapper, enter
`CUSA03173` as the folder inside the ZIP. For `CUSA03173.zip` with `eboot.bin` at
its root, leave that field blank. Both default to `CUSA03173/eboot.bin` on disk.
Keep the source files unchanged and available. Re-import as a new version when
they change.

An extracted ZIP folder normally shows one **Copy path** for the folder. If
setup asks for specific files, use **Add file to copy** on that folder in the
import form and enter each file’s path inside the ZIP plus an optional label.
These entries point into the same download and don’t change what gets hashed
or downloaded. Separate extracted selections from the same ZIP are grouped into
one download. Keeping a ZIP unchanged is still a separate delivery mode.

The store adds the installer and companions together for a fresh download. The
Desktop install dialog checks what this device still needs. Neither estimate
includes space the third-party installer may need later.

In the admin import form or version editor, set **Installer type** to **Recomp**
for a recompiled console game. You can also set its **Original console**. This
is a version label for the store, not a change to setup or Play. Existing
installer versions keep the **Installer** label until edited. Under **Store →
Game type**, **Recomp** and **Emulated** have separate console filters.

Enable **Delete companion downloads after setup** when importing a version or
in the admin version list, only for companions the installed game no longer
needs. Desktop checks the current server setting after setup succeeds and the
game location is known. It keeps the installer and its bundled support files,
installed games, and companions referenced by other installed installers. From
a pinned library game, it only removes tracked companion files from a matching
companion-only partial install. If you need those files for setup again, use
**Download missing files**, wait for the downloads to finish, then choose
**Run installer again**.

Loose folders and folders selected inside ZIPs use the same chunked download
queue as library games. Pause and resume from Downloads; after canceling an
incomplete companion, **Download missing files** reuses its completed chunks.
ZIP entries are sent as file data and written directly to the companion folder,
not downloaded as a ZIP for desktop extraction. The server allows up to 100,000
files per companion by default; set `DROP_INSTALLER_ASSET_MAX_FILES` to change it.

On the desktop, use **Copy path** once the companion finishes, or **Download
missing files** to retry an interrupted companion. Removing the installer
download does not remove the installed game or shared filesystem companions.
In **Companion files**, the active transfer shows its percentage and estimated
time remaining. Waiting transfers show their queue status without a progress bar.
Completed filesystem companions with the same source and destination name are
reused in the same install directory. Their files live in
`.drop-installer-assets` beside the installer downloads.

In Setup mode, admins can select companion files from a pinned version of
another library game. Drop reuses that version's downloaded files if available.
Otherwise it adds the source game to the player's library and queues just the
selected file, folder, or whole game, without installing its emulators. Use
**Update** on the source game's page to finish installing it. Drop does not
replace a different installed version automatically. If that version has the
same relative file, **Copy installed path** offers it with a warning. This does
not satisfy the pin; switch to the pinned version to use the normal **Copy path**.
The companion label does not rename or copy files inside a pinned game installation.

Admins can set an optional **Expected launch file**, relative to the installer
download folder. Use just the filename (for example, `regaliant-launcher.exe`)
when setup puts the launcher beside the installer, or give its path in a subfolder
(for example, `My Game/bin/Game.exe`). Desktop locates it automatically after
setup if the file exists. Otherwise, use **Locate game**. If setup put
the game beside the installer, you can select the installer download folder
itself. Removing the installer package does not remove the installed game files;
when the installer and game share a folder, Drop also leaves the installer files
there because the game may depend on them.
Server-enabled cloud saves are available after the game is located. For these
installs, `<base>` in a save definition means the located game folder, which
can be the installer download folder for a flat installation.
For an emulated installer, choose a compatible pinned emulator when importing.
Drop installs it as a Play dependency, not as part of the setup command. In
**Locate game** you can select a game file or use the game folder itself.

### Dev release verification

Test with matching dev Desktop and Server/Torrential builds on a non-production
server. Install the dev desktop beside stable and confirm separate app data and
download directories before connecting it.

- Import the 29,149-file Bloodborne tree as a single companion from a loose folder
  and each ZIP layout above. Pause/resume and cancel/retry after at least one
  chunk finishes. Compare chunk IDs in the depot's HTTP access log: only unfinished
  chunks should be requested again. Compare relative file names and SHA-256 hashes
  against the source tree. **Copy path** should become available only at completion
  and point to `CUSA03173`, not `.drop-installer-assets` or its managed subdirectory.
- Choose **Keep ZIP unchanged** and compare the copied ZIP's SHA-256 to the source.
  Separately choose **Extract one file** and check that only the named entry lands
  in the companion payload.
- Pin `Mario Kart World.nup` from an exact library version. Test with that version
  installed (no transfer), with no version installed (only the selected payload,
  no emulator queued, and **Update** can finish the source game), and with a
  different version installed (no overwrite; **Copy installed path** warns about
  the mismatch if the same relative file exists).
- Run setup, then **Locate game → Play** through shadPS4. Remove the installer
  download and check that the located game still exists. Check **Run installer
  again**, an existing loose-file bundle, and an ordinary game download separately.
- Leave companion cleanup off and verify a successful setup keeps its inputs.
  Enable it for the same version, then check that failed or cancelled setup
  keeps them and cleanup waits for a valid game location after success. Confirm
  a grouped ZIP disappears as one download, shared or busy inputs stay, and
  only tracked files from the exact companion-only partial library install are
  removed. Use **Download missing files → Run installer again** afterward.
- For setup versions with valid flat and nested launch hints, verify that **Play** is
  available without using **Locate game**. Verify that a missing launcher still
  opens the picker. Set a description and a `<base>` cloud-save location on the
  server, then check the Desktop library page and upload/restore a fixture save
  from the located game folder.
- Import the reported large ZIPs both in game mode and as archive-mode library
  versions pinned by an installer. Compare the ZIP byte count in the import task
  log with the source file size, and verify the resulting downloads.
- In the install dialog, confirm that companion sizes describe the selected
  files, not the full source game. Switch between install locations with and
  without enough free space. If the installer, companion, and emulator go to
  separate volumes, check that each volume is evaluated separately. A ready
  companion should not require extra space.
- In the download queue, confirm that the companion appears by name, not by its
  internal ID. Use the **⋯** menu to copy or open its folder. Delete one managed
  companion and redownload it with **Download missing files**; confirm the
  installer, located game, and other companions are untouched. Reused library
  files can be opened or copied but must be managed from their source game.

## Library controls

On a server game’s library page, **Manage library** lets you add or remove it
from the main library and toggle its custom collection memberships. Removing
it from the main library keeps its downloads and custom memberships. A game
that’s still installed but no longer in any collection appears under
**Installed outside library**.

Right-click a game in the library sidebar, or press **Shift+F10** on a focused
game, to open its available actions. Device-local games keep their own actions
and aren’t added to server collections.

## Administrator downloads page

**Admin → Downloads** lists server-hosted transfers, including separately
downloaded installer companions, with the game or companion name,
authenticated user/device, progress, status, and reported speed. It requires
administrator access or the `downloads:read` system API permission. External
downloads and imported game names are never reported.

Updated clients send best-effort snapshots approximately every two seconds.
Reporting failures never stop downloads. Older clients do not appear. Sessions
become disconnected after 15 seconds without a heartbeat and disappear after
60 seconds. **Download history** records supported clients’ reported transfers;
older transfers that were never reported cannot be backfilled. There is no
remote download control or authoritative server-bandwidth accounting.

The active registry is in memory and intended for a single server process,
matching the existing real-time services. Multiple server replicas require a
shared registry/pub-sub implementation. Server restarts recover active cards on
the next client heartbeat.

## Native build dependencies

RAR5 requires **libarchive 3.4 or newer** (a current patched release is recommended).
Linux builds need `pkg-config` and `libarchive-dev` alongside Tauri's GTK/WebKit
dependencies. The deb/rpm packages declare the libarchive runtime dependency.
The RPM dependency is unversioned because Tauri treats each entry as a literal
dependency name rather than parsing version constraints. RPM installations still
need libarchive 3.4 or newer for RAR5 support.

For Windows/MSVC, install the static libraries through vcpkg and set these
environment variables before building (release CI does this automatically):

```powershell
vcpkg install "libarchive[core,bzip2,lz4,lzma,zstd]:x64-windows-static-md"
$env:VCPKGRS_TRIPLET = "x64-windows-static-md"
$env:LIBARCHIVE_STATIC = "1"
$env:LIBARCHIVE_LIB_DIR = "$env:VCPKG_ROOT/installed/x64-windows-static-md/lib"
$env:LIBARCHIVE_INCLUDE_DIR = "$env:VCPKG_ROOT/installed/x64-windows-static-md/include"
```

On macOS, install a current `libarchive` with Homebrew and add its
`lib/pkgconfig` directory to `PKG_CONFIG_PATH` when building.
