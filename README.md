<h2 align="center">
  <a href=#><img src="https://raw.githubusercontent.com/armbian/.github/master/profile/logosmall.png" alt="Armbian logo"></a>
  <br><br>
</h2>

# Armbian Imager

## Purpose of This Repository

Armbian Imager is the official cross-platform desktop tool for downloading and flashing Armbian OS images onto SD cards and USB drives for 300+ single-board computers. This repository contains its source: a React frontend wrapped in a Tauri shell with a Rust backend that handles device detection, decompression, writing, and verification.

## Features

- Works with 300+ boards, with filtering and board metadata from armbian.com
- Disk safety checks, checksum validation, and post-write verification
- Native builds for Linux, Windows, and macOS, on x64 and ARM64
- Multi-language interface (20 locales) that follows your system language by default
- Built-in application updates signed with a Tauri updater key
- First-boot autoconfig: user, hostname, locale, Wi-Fi, SSH key, written directly into the image's ext4 rootfs
- QDL (EDL) flashing path for Qualcomm-based boards (e.g. Arduino UNO Q)

## Testimonials

> "What a fantastic tool for getting people started with a non Raspberry PI"
> *Interfacing Linux*, hardware and software guides for Linux creatives ([source](https://www.youtube.com/watch?v=RAxQebKsnuc))

> "A proper multi-platform desktop app that actually works, which is rarer than you'd think."
> *Bruno Verachten*, Senior Developer Relations Engineer ([source](https://www.linkedin.com/pulse/adding-risc-v-support-armbian-imager-tale-qemu-tauri-deja-verachten-86fxe))

> "The Upcoming Armbian Imager Tool is a Godsend for Non-Raspberry Pi SBC Owners"
> *Sourav Rudra*, It's FOSS ([source](https://itsfoss.com/news/armbian-imager-quietly-debuts/))

> "According to Armbian, this results in less RAM and storage usage and a faster experience."
> *Jordan Gloor*, HowtoGeek.com ([source](https://www.howtogeek.com/armbians-raspberry-pi-imager-alternative-is-here/))

> "It's super easy to write an operating system... I'm always happy when an Armbian version comes out because you've got more stability and much more compatibility."
> *leepspvideo*, Simple Linux install for 300+ Arm devices ([source](https://www.youtube.com/watch?v=vUvGD2GSALI))

## Download

Prebuilt binaries are available for every supported platform on the [Releases page](https://github.com/armbian/imager/releases).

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
|----------|-------------|-------|
| macOS | Intel x64 | Full support |
| macOS | Apple Silicon | Native ARM64 build |
| Windows | x64 | Requires Administrator privileges |
| Windows | ARM64 | Native ARM64 build, requires Administrator privileges |
| Linux | x64 | Uses lsblk for detection and UDisks2/polkit for elevated device access |
| Linux | ARM64 | Native ARM64 build |

### Supported Languages

English, Italian, German, French, Spanish, Portuguese, Portuguese (Brazil), Dutch, Polish, Russian, Chinese, Japanese, Korean, Ukrainian, Turkish, Slovenian, Swedish, Croatian, Greek, Serbian.

## Tech Stack

- **Frontend:** TypeScript + React 19, bundled by Vite 8, internationalized with i18next/react-i18next, icons from lucide-react. Styling via plain CSS modules under `src/styles/`.
- **Desktop shell:** [Tauri 2](https://tauri.app/) (`src-tauri/`), with the `shell`, `dialog`, `updater`, `process`, and `store` plugins.
- **Backend:** Rust (edition 2021, MSRV 1.90) using `tokio`, `reqwest` (rustls), `serde`, and decompression via `lzma-rust2`, `xz2`, `bzip2`, `flate2`, and `zstd`. Hashing with `sha2`.
- **Platform integration:** `udisks2`/`zbus` on Linux, `core-foundation` on macOS, `windows-sys` on Windows.
- **QDL (Qualcomm EDL) flashing:** `qdl` crate + `nusb`.
- **In-repo crate:** [`crates/armbian-write-conf`](crates/armbian-write-conf/) — writes the first-boot autoconfig file into an image's ext4 rootfs, in userspace, with pre- and post-write validation. Uses `gptman`, `mbrman`, `ext4-view`, and a vendored `armbian-ext4fs`.
- **Linting:** ESLint 9 (flat config) with `typescript-eslint`, `eslint-plugin-react-hooks`, `eslint-plugin-react-refresh`.

## Repository Layout

```
.
├── src/                    # React 19 frontend (TypeScript)
│   ├── components/         # UI (flash, settings, layout, modals, shared, ...)
│   ├── hooks/              # Custom React hooks (Tauri IPC wrappers, async data, ...)
│   ├── config/             # Static data: boards, OS info, badges, i18n, ...
│   ├── contexts/           # Theme, motion, update contexts
│   ├── locales/            # 20 translation files (en.json is the source of truth)
│   ├── styles/             # Plain CSS
│   └── utils/              # Shared helpers
├── src-tauri/              # Tauri 2 shell + Rust backend
│   ├── src/
│   │   ├── commands/       # Tauri IPC commands
│   │   ├── devices/        # Per-OS device enumeration (linux/macos/windows)
│   │   ├── flash/          # Per-OS write + verify paths
│   │   ├── qdl/            # Qualcomm EDL flashing support
│   │   ├── dev_scenarios/  # Debug-only emulator (devices, network, vdisk, ...)
│   │   └── ...             # cache, download, decompress, logging, ssh_keys, ...
│   ├── capabilities/       # Tauri capability manifests
│   ├── icons/              # App icons (desktop, iOS, Android)
│   └── tauri.conf.json     # Tauri configuration (plus .dev / .debug variants)
├── crates/
│   └── armbian-write-conf/ # ext4 autoconfig writer (MIT), with its own tests
├── scripts/
│   ├── locales/            # check-parity + AI-assisted sync of locale files
│   └── setup/              # Install helpers for Linux / macOS / Windows
├── public/                 # Static assets served by Vite
└── index.html              # Vite entry HTML
```

## Development

Setup, build instructions, and project layout are kept in [DEVELOPMENT.md](DEVELOPMENT.md). The short version:

```bash
git clone https://github.com/armbian/imager.git && cd imager
bash scripts/setup/install.sh   # or install-linux.sh / install-macos.sh / install-windows.ps1
npm install
npm run tauri:dev
```

Requirements are Node.js ≥ 22.12 (the repo pins the current LTS in `.nvmrc`) and Rust ≥ 1.90, plus the system WebView dependencies for your OS (see DEVELOPMENT.md).

### Available npm scripts

| Command | Description |
|---------|-------------|
| `npm run dev` | Vite dev server (frontend only) |
| `npm run tauri:dev` | Full app with hot reload |
| `npm run build` | Production frontend build |
| `npm run build:dev` | Development-mode frontend build |
| `npm run tauri:build` | Production distributable |
| `npm run tauri:build:dev` | Debug build with symbols |
| `npm run lint` | ESLint |
| `npm run preview` | Preview the built frontend |
| `npm run clean` | Remove `node_modules`, `dist`, `src-tauri/target` |

### Dev Scenarios

Development and debug builds ship a "Dev Scenarios" panel that drives an in-process emulator for fake devices, network faults, and file-backed virtual disks. The compile-time flag `__DEV_SCENARIOS__` (set in [`vite.config.ts`](vite.config.ts)) ensures none of it reaches release builds — CI verifies both the Rust binary and the `dist/` bundle are clean.

## Continuous Integration

Builds, lint, tests, release packaging, locale sync, and housekeeping all run on GitHub Actions. A live overview of every workflow and its status for this repository lives at:

- https://actions.armbian.com/?repo=imager

## Contributing

Please read [CONTRIBUTING.md](CONTRIBUTING.md) and the [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Translations go in [`src/locales/`](src/locales/) and must keep key parity with `en.json` — `scripts/locales/check-parity.mjs` enforces this in CI.

## Why We Sign Our Code

Downloading software shouldn't take a leap of faith. Every Windows release is cryptographically signed, so you can confirm the binary is exactly what we built and hasn't been tampered with on the way to you.

This is possible thanks to [SignPath Foundation](https://signpath.org?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager), which gives free code signing certificates to open source projects, and [SignPath.io](https://signpath.io?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager) for the signing infrastructure.

## License

Armbian Imager is distributed under the GNU General Public License, either version 2 or (at your option) any later version. Version 2 is the floor, so the terms stay compatible with the [Armbian build framework](https://github.com/armbian/build).

SPDX-License-Identifier: `GPL-2.0-or-later`

The full text is in [LICENSE](LICENSE). A few bundled components keep their own terms: the `armbian-write-conf` crate and its vendored `armbian-ext4fs` fork are `MIT`, and the language flag graphics from [Twemoji](https://github.com/jdecked/twemoji) are `CC-BY-4.0`. Per-file details are in [`src-tauri/packaging/copyright`](src-tauri/packaging/copyright).

---

<p align="center">
  <sub>Made with ❤️ by the Armbian community</sub>
</p>
