<h2 align="center">
  <a href=#><img src="https://raw.githubusercontent.com/armbian/.github/master/profile/logosmall.png" alt="Armbian logo"></a>
  <br><br>
</h2>

# Armbian Imager

## Purpose of This Repository

Armbian Imager is the official desktop tool for downloading and flashing Armbian OS images to SD cards and USB drives on single-board computers. It validates the target disk before writing, checks the image checksum, and verifies the write afterwards so a bad download or the wrong disk doesn't turn into a broken card.

## Features

- Works with 300+ boards, with filtering and metadata from armbian.com
- Disk safety checks, checksum validation, and post-write verification
- Native builds for Linux, Windows, and macOS, on x64 and ARM64
- Multi-language interface (20 languages) that follows your system language by default
- First-boot autoconfig profiles written into the image's ext4 rootfs before flashing
- Built-in application updates
- Small binary with few runtime dependencies

## Download

Prebuilt binaries are available from the [GitHub Releases page](https://github.com/armbian/imager/releases).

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
| Windows | x64 | Requires Administrator privileges, code-signed |
| Windows | ARM64 | Native ARM64 build, requires Administrator privileges |
| Linux | x64 | Uses UDisks2/polkit for elevated device access |
| Linux | ARM64 | Native ARM64 build |

### Supported Languages

English, Italian, German, French, Spanish, Portuguese, Portuguese (Brazil), Dutch, Polish, Russian, Chinese, Japanese, Korean, Ukrainian, Turkish, Slovenian, Swedish, Croatian, Greek, Serbian.

## Tech Stack

Armbian Imager is a [Tauri 2](https://tauri.app) desktop application.

- **Frontend:** TypeScript + React 19, built with Vite 8. Internationalisation via `i18next` / `react-i18next`.
- **Backend:** Rust (edition 2021, MSRV 1.90), asynchronous runtime via Tokio, HTTP via `reqwest` (rustls). Decompression covers xz, bzip2, gzip, and zstd.
- **In-repo crate:** `crates/armbian-write-conf/` writes a first-boot config file into the ext4 rootfs of a raw disk image in userspace (supports GPT and MBR images), then validates it.
- **Device access:** `lsblk` plus UDisks2/polkit on Linux, `DiskArbitration` / Authorization Services on macOS, Win32 ioctls on Windows.
- **QDL:** Qualcomm Emergency Download support via [`qdlrs`](https://github.com/qualcomm/qdlrs) for EDL-based boards (e.g. Arduino UNO Q).

## Repository Layout

```
.
├── src/                       # React + TypeScript frontend
│   ├── components/            # UI: flash, layout, settings, autoconfig, modals, shared, dev
│   ├── hooks/                 # Custom React hooks (Tauri IPC, async data, device monitor, ...)
│   ├── contexts/              # Theme, motion, update contexts
│   ├── config/                # Static config (i18n, image filters, qdl boards, ...)
│   ├── locales/               # 20 translation files
│   ├── styles/                # CSS
│   ├── utils/                 # Shared helpers
│   └── types/                 # TypeScript type declarations
├── src-tauri/                 # Rust backend (Tauri)
│   ├── src/
│   │   ├── commands/          # Tauri IPC commands
│   │   ├── devices/           # Per-OS device enumeration
│   │   ├── flash/             # Per-OS writers and verification
│   │   ├── qdl/               # Qualcomm EDL flashing
│   │   ├── dev_scenarios/     # Debug-build emulator (dev only)
│   │   ├── images/            # Image metadata and filters
│   │   ├── paste/             # paste.armbian.com log upload
│   │   └── utils/             # HTTP, paths, errors, progress, ...
│   ├── capabilities/          # Tauri capability manifests
│   ├── icons/                 # App icons (desktop + iOS/Android assets)
│   ├── packaging/copyright    # Per-component licence summary
│   └── tauri.conf.json        # Tauri configuration (plus dev/debug variants)
├── crates/armbian-write-conf/ # In-repo crate: write autoconfig into ext4 rootfs
├── scripts/
│   ├── locales/               # Locale parity check and AI sync
│   └── setup/                 # Cross-platform dev setup scripts
├── public/                    # Static frontend assets
└── index.html                 # Vite entry HTML
```

## Development

Setup, prerequisites, build instructions, and architecture notes are in [DEVELOPMENT.md](DEVELOPMENT.md). The short version:

```bash
git clone https://github.com/armbian/imager.git && cd imager
bash scripts/setup/install.sh
npm install
npm run tauri:dev
```

Node.js ≥ 22.12.0 and a recent stable Rust toolchain are required. The pinned Node version lives in [`.nvmrc`](.nvmrc).

## Continuous Integration

Builds, tests, locale syncs, and release automation run as GitHub Actions workflows under [`.github/workflows/`](.github/workflows/). A live overview of the status of every workflow in this repository is available at:

<https://actions.armbian.com/?repo=imager>

## Contributing

We welcome bug reports, feature ideas, pull requests, and translation improvements. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md) before you start.

Translations live in [`src/locales/`](src/locales/). When adding or removing a key, update all 20 locale files so they stay in parity — CI runs `scripts/locales/check-parity.mjs` on every PR.

## Why We Sign Our Code

Downloading software shouldn't take a leap of faith. Every Windows release is cryptographically signed, so you can confirm the binary is exactly what we built and hasn't been tampered with on the way to you.

This is possible thanks to [SignPath Foundation](https://signpath.org?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager), which provides free code signing certificates to open source projects, and [SignPath.io](https://signpath.io?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager) for the signing infrastructure.

## License

Armbian Imager is distributed under the GNU General Public License, either version 2 or (at your option) any later version. Version 2 is the floor, so the terms stay compatible with the [Armbian build framework](https://github.com/armbian/build).

`SPDX-License-Identifier: GPL-2.0-or-later`

The full text is in [LICENSE](LICENSE). A few bundled components keep their own terms: the `armbian-write-conf` crate (and its vendored `armbian-ext4fs` fork) is `MIT`. Per-file details are in [`src-tauri/packaging/copyright`](src-tauri/packaging/copyright).

---

<p align="center">
  <sub>Made with ❤️ by the Armbian community</sub>
</p>
