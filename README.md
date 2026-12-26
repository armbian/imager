<h2 align="center">
  <a href=#><img src="https://raw.githubusercontent.com/armbian/.github/master/profile/logosmall.png" alt="Armbian logo"></a>
  <br><br>
</h2>

# Armbian Imager

## Purpose of This Repository

Armbian Imager is the official cross-platform desktop application for downloading, writing, and verifying Armbian OS images onto SD cards, USB drives, and other target devices for single-board computers. This repository contains its React frontend, Tauri/Rust backend, and the supporting workspace crates.

## Features

- Supports 300+ boards, with filtering and board metadata from armbian.com
- Disk safety checks, checksum validation, and post-write verification
- Native builds for Linux, Windows, and macOS, on x64 and ARM64
- First-boot autoconfig: writes a configuration file directly into an ext4 rootfs of a RAW image
- QDL (Qualcomm Device Loader) flashing path for EDL-based boards (e.g. Arduino UNO Q)
- Multi-language UI in 20 locales, auto-detected from the system language
- Built-in application updates signed via the Tauri updater
- Code-signed Windows releases, courtesy of [SignPath Foundation](https://signpath.org?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager)

## Download

Prebuilt binaries are published on the [Releases page](https://github.com/armbian/imager/releases).

| <a href="https://github.com/armbian/imager/releases"><img src="https://cdn.jsdelivr.net/npm/simple-icons@v11/icons/apple.svg" width="24"><br><strong>macOS</strong></a> | <a href="https://github.com/armbian/imager/releases"><img src="https://cdn.jsdelivr.net/npm/simple-icons@v11/icons/windows11.svg" width="24"><br><strong>Windows</strong></a> | <a href="https://github.com/armbian/imager/releases"><img src="https://cdn.jsdelivr.net/npm/simple-icons@v11/icons/linux.svg" width="24"><br><strong>Linux</strong></a> |
|:---:|:---:|:---:|
| Intel & Apple Silicon | x64 & ARM64 (code-signed) | x64 & ARM64 |
| `.dmg` / `.app.zip` | `.exe` / `.msi` | `.deb` / `.AppImage` |

## How It Works

1. **Pick a manufacturer.** Choose one of the supported SBC vendors, or load your own image file.
2. **Pick a board.** Boards show real photos and metadata from armbian.com.
3. **Pick an image.** Desktop or server, a kernel branch, and a stable, nightly, or rolling release build.
4. **Flash.** The app downloads, decompresses, writes, and verifies for you.

## Platform Support

| Platform | Architecture | Notes |
|----------|--------------|-------|
| macOS | Intel x64 | Full support |
| macOS | Apple Silicon | Native ARM64 build |
| Windows | x64 | Requires Administrator privileges |
| Windows | ARM64 | Native ARM64 build, requires Administrator privileges |
| Linux | x64 | Uses lsblk for detection and UDisks2/polkit for elevated device access |
| Linux | ARM64 | Native ARM64 build |

### Supported Languages

English, Italian, German, French, Spanish, Portuguese, Portuguese (Brazil), Dutch, Polish, Russian, Chinese, Japanese, Korean, Ukrainian, Turkish, Slovenian, Swedish, Croatian, Greek, Serbian.

Locale files live under [`src/locales/`](src/locales/); `en.json` is the source of truth and the other files are kept in parity by [`scripts/locales/check-parity.mjs`](scripts/locales/check-parity.mjs) and [`scripts/locales/sync-locales.js`](scripts/locales/sync-locales.js).

## Tech Stack

- **Frontend:** TypeScript + React 19, bundled with Vite 8, internationalized with i18next and react-i18next
- **Desktop shell:** [Tauri 2](https://tauri.app/) with the `shell`, `dialog`, `updater`, `process`, and `store` plugins
- **Backend:** Rust (edition 2021, rust-version 1.90), with `tokio`, `reqwest` (rustls), `serde`, and decompressors for xz, bzip2, gzip, and zstd
- **Image writing:** in-repo [`armbian-write-conf`](crates/armbian-write-conf/) crate, built on `gptman`, `mbrman`, and `ext4-view`, for injecting first-boot config into an ext4 rootfs
- **QDL:** Qualcomm `qdlrs` + `nusb` for EDL flashing
- **Platform integration:** `udisks2` + `zbus` on Linux, `core-foundation` on macOS, `windows-sys` on Windows
- **Tooling:** ESLint 9, TypeScript 5.9, Cargo

## Repository Layout

```text
imager/
├── src/                      React 19 frontend
│   ├── components/           UI: autoconfig wizard, flash, layout, modals, settings, shared, dev
│   ├── config/               App config (i18n, autoconfig, boards, filters, ...)
│   ├── contexts/             React contexts (theme, motion, updates)
│   ├── hooks/                Custom hooks (Tauri IPC, flash, dev scenarios, ...)
│   ├── locales/              20 translation JSON files
│   ├── styles/               CSS modules per view
│   ├── types/                Shared TS types
│   ├── utils/                Frontend utilities
│   ├── App.tsx / main.tsx    Entry points
│   └── i18n.ts               i18n bootstrap
├── src-tauri/                Tauri (Rust) backend
│   ├── src/
│   │   ├── commands/         Tauri IPC commands
│   │   ├── config/           Backend config
│   │   ├── devices/          Per-OS block device detection (linux/macos/windows)
│   │   ├── dev_scenarios/    Debug-only emulator (fake devices, flash sim, network)
│   │   ├── flash/            Platform writers and verification
│   │   ├── images/           Image catalog and filtering
│   │   ├── qdl/              QDL / EDL flashing
│   │   ├── paste/            paste.armbian.com log upload
│   │   ├── utils/, logging/  Shared helpers
│   │   └── main.rs           Entry point
│   ├── capabilities/         Tauri capability files
│   ├── icons/                App icons (desktop + Android + iOS)
│   ├── packaging/copyright   Per-file license info
│   └── tauri*.conf.json      Tauri configs (release / debug / dev)
├── crates/
│   └── armbian-write-conf/   First-boot autoconfig writer for ext4 rootfs
├── scripts/
│   ├── locales/              Locale parity check and AI-assisted sync
│   └── setup/                Developer environment installers (Linux/macOS/Windows)
├── public/                   Static assets served by Vite
└── .github/                  Issue templates, dependabot, labels, workflows
```

## Development

See [DEVELOPMENT.md](DEVELOPMENT.md) for the full guide. The essentials:

```bash
git clone https://github.com/armbian/imager.git && cd imager
bash scripts/setup/install.sh   # Linux/macOS; use install-windows.ps1 on Windows
npm install
npm run tauri:dev
```

Prerequisites (as declared by this repo):

- Node.js `>=22.12.0` (see [`package.json`](package.json) and [`.nvmrc`](.nvmrc))
- Rust `>=1.90` (see [`src-tauri/Cargo.toml`](src-tauri/Cargo.toml))

Useful scripts:

| Command | Description |
|---------|-------------|
| `npm run dev` | Vite dev server (frontend only) |
| `npm run tauri:dev` | Full app with hot reload |
| `npm run build` | Production frontend build |
| `npm run tauri:build` | Production desktop bundle |
| `npm run lint` | ESLint |
| `npm run clean` | Remove `node_modules`, `dist`, and `src-tauri/target` |

Before opening a PR, run the same checks CI runs:

```bash
npm run lint
npx tsc --noEmit -p tsconfig.app.json
node scripts/locales/check-parity.mjs
(cd src-tauri && cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings)
```

Debug builds also expose a Dev Scenarios panel (flask icon bottom-right, `Cmd/Ctrl+Shift+D`) with simulated devices, flash outcomes, and network faults. Release builds strip it out and CI verifies both the binary and the frontend bundle contain none of it.

## Continuous Integration

CI covers frontend/Rust linting, cross-platform builds, releases, locale sync, label sync, PR test builds, and housekeeping. See the live CI overview for this repository:

- [actions.armbian.com — imager](https://actions.armbian.com/?repo=imager)

## Contributing

Issues, pull requests, and translations are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

Other ways to get involved:

- [Become a board maintainer](https://docs.armbian.com/Board_Maintainers_Procedures_and_Guidelines/)
- [Help cover running costs](https://forum.armbian.com/subscriptions/)
- [Help the community on the forum](https://forum.armbian.com/)

## Why We Sign Our Code

Downloading software shouldn't take a leap of faith. Every Windows release is cryptographically signed, so you can confirm the binary is exactly what we built and hasn't been tampered with on the way to you.

This is possible thanks to [SignPath Foundation](https://signpath.org?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager), which gives free code signing certificates to open source projects, and [SignPath.io](https://signpath.io?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager) for the signing infrastructure.

## License

Armbian Imager is distributed under the GNU General Public License, either version 2 or (at your option) any later version. Version 2 is the floor, so the terms stay compatible with the [Armbian build framework](https://github.com/armbian/build).

SPDX-License-Identifier: `GPL-2.0-or-later`

The full text is in [LICENSE](LICENSE). A few bundled components keep their own terms: the `armbian-write-conf` crate (and its vendored `armbian-ext4fs` fork) is `MIT`. Per-file details are in [`src-tauri/packaging/copyright`](src-tauri/packaging/copyright).

---

<p align="center">
  <sub>Made with ❤️ by the Armbian community</sub>
</p>
