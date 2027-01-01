# Development

How to run, understand, and build Armbian Imager. To send a change, read [CONTRIBUTING.md](CONTRIBUTING.md) too.

**On this page:** [Set up](#set-up) · [Everyday commands](#everyday-commands) · [Try it without a board](#try-it-without-a-board) · [How it works](#how-it-works) · [Where things are](#where-things-are) · [Build installers](#build-installers) · [Release](#release) · [Troubleshooting](#troubleshooting)

## Set up

You need **Node.js 22.18** or newer (we use 26), **Rust 1.92** or newer, and the libraries of your system. The setup script installs what is missing, but it doesn't upgrade the Node.js or Rust you already have.

```bash
git clone https://github.com/armbian/imager.git
cd imager
bash scripts/setup/install.sh
npm install
npm run tauri:dev
```

On Windows, run this from PowerShell as Administrator in place of `install.sh`:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup\install.ps1
```

<details>
<summary>What the script installs, if you'd rather do it by hand</summary>

| System | Packages |
|:--|:--|
| Linux | GTK 3, WebKitGTK 4.1, and a compiler. The packages for Debian, Ubuntu, Fedora, Arch, and the systems based on them are in [`linux.sh`](scripts/lib/linux.sh) |
| macOS | Xcode Command Line Tools, and Homebrew if Node.js is missing |
| Windows | Visual Studio Build Tools 2022 with C++, WebView2 Runtime, through Chocolatey |

</details>

## Everyday commands

| Command | What it does |
|:--|:--|
| `npm run tauri:dev` | Runs the app and reloads it when you save |
| `npm run dev` | Runs only the frontend in a browser. Nothing that needs the backend works |
| `npm run lint` | Checks the frontend with ESLint |
| `npm test` | Runs the frontend tests |
| `npm run tauri:build:dev` | Builds a debug version of the app |
| `npm run licenses` | Makes the list of library licenses that `tauri:dev` shows in About. Packages make it by themselves |
| `npm run clean` | Deletes `node_modules`, `dist`, and the Rust build |

The list of licenses needs `cargo-about`, downloaded the first time. It has no build for Intel Macs, so there install it yourself: `cargo install --locked --features cli cargo-about@0.9.3`.

The checks to run before a pull request are in [CONTRIBUTING.md](CONTRIBUTING.md#checks).

## Try it without a board

Debug builds have a simulator, so you can work on the app without risking a disk. Open it with the flask button in the bottom right corner or with `Cmd/Ctrl+Shift+D`. It can fake:

- **Devices:** SD cards, USB drives, system disks, and Qualcomm boards, plugged in and pulled out
- **Flash results:** write errors, failed verification, a card removed halfway, a refused password, a slow card
- **Images and disks:** test images of any size, and virtual disks on macOS
- **Network problems:** no connection, slow downloads, server errors, a wrong checksum

While something is simulated, the window has an amber frame. Release builds don't contain any of this, and CI checks that.

## How it works

The interface is React. Disks, files, and downloads are handled in Rust, and [Tauri](https://tauri.app/) connects the two.

```mermaid
flowchart LR
  UI["React components"] --> H["useTauri.ts"]
  H -- "invoke" --> C["Rust commands"]
  C --> A["Armbian API"]
  C --> D["Device detection"]
  C --> F["Download, write, verify"]
  F --> S["Shared state"]
  S -. "read every 250 ms" .-> UI
```

- **The backend sends no events.** Long jobs write their progress to shared state, and the frontend reads it.
- **Every call to our commands goes through [`useTauri.ts`](src/hooks/useTauri.ts).** To add a command, write it in `src-tauri/src/commands/`, register it in `main.rs`, and wrap it there. Only the system language is read directly, in `src/i18n.ts`, before React starts.
- **Choices go in order:** manufacturer, board, image, device. Changing one clears the ones after it.
- **Fixed values have one home:** `src/config/` for the frontend, `src-tauri/src/config/mod.rs` for the backend, and `src/styles/theme.css` for colors and spacing.

### From click to finished card

1. The image is downloaded and checked against its SHA256. It stays compressed in the cache, and next time this step is skipped.
2. The image is decompressed into a temporary copy. If you picked a first-boot profile, it is written into that copy.
3. The backend looks for the device again and stops if it isn't the one you confirmed.
4. The copy is written and flushed to the device.
5. The device is read back and compared byte by byte, unless you turned verification off. Then the copy is deleted.

Your own image files can be XZ, GZ, BZ2, or ZST. They are decompressed when the flash starts, and the file you picked never changes.

Qualcomm boards in EDL mode skip the disk steps: `src-tauri/src/qdl/` talks to them over USB.

### What changes on each system

| | Linux | macOS | Windows |
|:--|:--|:--|:--|
| **Finds disks with** | `lsblk` and sysfs | DiskArbitration | Win32 device calls |
| **Asks permission** | Before writing, with polkit | Before downloading, with password or Touch ID | When the app starts, as Administrator |
| **Opens the disk with** | UDisks2 | `authopen` | `CreateFileW` |
| **Code in** | `devices/linux`, `flash/linux` | `devices/macos`, `flash/macos` | `devices/windows`, `flash/windows` |

### Where the data comes from

| Data | Source |
|:--|:--|
| Boards, images, photos, vendor logos | `api.armbian.com/api/v1` |
| Loaders for Qualcomm boards | `api.armbian.com/api/v1/qdl/blob` |
| Tips on the home page | `github.armbian.com/featured.json` |
| App updates and release notes | GitHub releases of this repository |
| Uploaded logs | `paste.armbian.com` |

JSON requests to the API need the header `X-Armbian-Client: armbian-imager`.

## Where things are

```
src/                        Frontend, React and TypeScript
├── App.tsx                 The user's choices and the flash in progress
├── components/
│   ├── layout/             Home page and the four selection steps
│   ├── flash/              Flash screen
│   ├── autoconfig/         First-boot profiles: picker and guided setup
│   ├── settings/           Settings and the profile editor
│   ├── shared/             Used in more than one place
│   └── dev/                Simulator, debug builds only
├── hooks/                  State and side effects
├── config/                 Constants, badges, logos, languages
├── utils/                  Helpers shared by components and hooks
├── styles/                 CSS
└── locales/                Texts, one folder for each language

src-tauri/src/              Backend, Rust
├── commands/               What the frontend can call
├── devices/                Finding disks
├── flash/                  Writing and verifying
├── qdl/                    Qualcomm boards
├── images/                 Armbian API
├── utils/                  Helpers shared by the backend
├── autoconfig.rs           First-boot profiles
├── download.rs
├── decompress.rs
├── working_copy.rs         The temporary copy of one flash
├── errors.rs               Every error the backend returns, by code
└── cache.rs

catalog/errors.json         Every error code: whether Retry helps, whether the image is to blame
crates/armbian-write-conf/  Edits files inside an image without mounting it
scripts/                    Setup, builds, checks
tests/
├── frontend/               Frontend tests
└── backend/                Backend tests, same folders as src-tauri/src/
```

## Build installers

| Command | Result | Runs on |
|:--|:--|:--|
| `./scripts/build/build-macos.sh` | `.dmg` for Apple Silicon and Intel | macOS |
| `./scripts/build/build-linux.sh` | `.deb` for x64 and ARM64, no AppImage | Any system with Docker |
| `npx tauri build --bundles msi,nsis`, with the option below | `.msi` and `.exe` | Windows |

The scripts put the files in `releases/`. Add `--dev` for a debug build or `--clean` to start from scratch. `build-linux.sh` also takes `--x64` or `--arm64` to build only one.

Tauri asks the Finder to lay out the window of the `.dmg`, and our builds skip that, so the window is saved in `src-tauri/dmg-window.DS_Store`. After a change to `bundle.macOS.dmg` in `tauri.conf.json`, run `node scripts/build/save-dmg-window.mjs` on a Mac.

The Windows command stops without our signing key for updates, unless you add this option. On any system, it builds only for the computer you're on (on Windows, use Git Bash):

```bash
npx tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'
```

The result is in `src-tauri/target/release/bundle/`.

## Release

For maintainers. Push a tag, and `maintenance-release.yml` does the rest:

```bash
git tag v2.6.0
git push origin v2.6.0
```

It takes the version from the tag, builds every package, signs the Windows and macOS files, and opens a draft release. The draft is published only when every build is done. If one fails, the release stays a draft.

While the builds run, copy [`.github/RELEASE_NOTES_TEMPLATE.md`](.github/RELEASE_NOTES_TEMPLATE.md) into the draft, above the list GitHub wrote, and attach the cover as `cover.png`. Do it before the last build ends: the release publishes itself.

To try all the builds without publishing anything, run `maintenance-build.yml` by hand from the Actions tab.

## Troubleshooting

| Problem | Solution |
|:--|:--|
| `cargo metadata failed` | Rust is missing. Run the setup script or install it from [rustup.rs](https://rustup.rs) |
| `glib-2.0 not found` on Linux | Run `bash scripts/setup/install.sh` |
| Compiler not found on macOS | Run `xcode-select --install` |
| Compiler not found on Windows | Run `install.ps1` as Administrator |
| Errors from `node_modules` | Use Node.js 26, then run `npm ci` |

Still stuck? [Open an issue](https://github.com/armbian/imager/issues) with your system, the output of `node --version` and `rustc --version`, and the full error.
