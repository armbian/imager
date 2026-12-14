<h2 align="center">
  <a href=#><img src="https://raw.githubusercontent.com/armbian/.github/master/profile/logosmall.png" alt="Armbian logo"></a>
  <br><br>
</h2>

# Armbian Imager

## Purpose of This Repository

Armbian Imager is the official cross-platform desktop tool for downloading, validating, and flashing Armbian OS images to SD cards, USB drives, and EDL-capable Qualcomm boards. It performs disk safety checks, checksum validation, and post-write verification so a bad download or the wrong target disk doesn't turn into a broken card.

### Features

- Works with 300+ boards, with filtering and metadata sourced from armbian.com
- Disk safety checks, checksum validation, and post-write verification
- Native builds for Linux, Windows, and macOS, on x64 and ARM64
- First-boot autoconfig profiles (user, SSH keys, network, locale) written directly into the image's ext4 rootfs
- QDL / EDL flashing for Qualcomm-based boards (e.g. Arduino UNO Q)
- Multi-threaded decompression (xz, zstd, gzip, bzip2)
- 20-language interface, auto-detected from system locale
- Built-in application updater with signed releases

### Testimonials

> "What a fantastic tool for getting people started with a non Raspberry PI"
> *Interfacing Linux* ([source](https://www.youtube.com/watch?v=RAxQebKsnuc))

> "A proper multi-platform desktop app that actually works, which is rarer than you'd think."
> *Bruno Verachten*, Senior Developer Relations Engineer ([source](https://www.linkedin.com/pulse/adding-risc-v-support-armbian-imager-tale-qemu-tauri-deja-verachten-86fxe))

> "The Upcoming Armbian Imager Tool is a Godsend for Non-Raspberry Pi SBC Owners"
> *Sourav Rudra*, It's FOSS ([source](https://itsfoss.com/news/armbian-imager-quietly-debuts/))

> "According to Armbian, this results in less RAM and storage usage and a faster experience."
> *Jordan Gloor*, HowtoGeek.com ([source](https://www.howtogeek.com/armbians-raspberry-pi-imager-alternative-is-here/))

> "It's super easy to write an operating system... I'm always happy when an Armbian version comes out because you've got more stability and much more compatibility."
> *leepspvideo* ([source](https://www.youtube.com/watch?v=vUvGD2GSALI))

## Download

Prebuilt binaries are published on the [releases page](https://github.com/armbian/imager/releases).

| <a href="https://github.com/armbian/imager/releases"><img src="https://cdn.jsdelivr.net/npm/simple-icons@v11/icons/apple.svg" width="24"><br><strong>macOS</strong></a> | <a href="https://github.com/armbian/imager/releases"><img src="https://cdn.jsdelivr.net/npm/simple-icons@v11/icons/windows11.svg" width="24"><br><strong>Windows</strong></a> | <a href="https://github.com/armbian/imager/releases"><img src="https://cdn.jsdelivr.net/npm/simple-icons@v11/icons/linux.svg" width="24"><br><strong>Linux</strong></a> |
|:---:|:---:|:---:|
| Intel & Apple Silicon | x64 & ARM64 (code-signed) | x64 & ARM64 |
| `.dmg` / `.app.zip` | `.exe` / `.msi` | `.deb` / `.AppImage` |

## How It Works

1. **Pick a manufacturer.** Choose a supported SBC vendor, or load a local image file.
2. **Pick a board.** Boards show real photos and metadata from armbian.com.
3. **Pick an image.** Desktop or server, kernel branch, and a stable, nightly, or rolling release build.
4. **Flash.** The app downloads, decompresses, writes, and verifies for you.

## Platform Support

| Platform | Architecture | Notes |
|----------|-------------|-------|
| macOS | Intel x64 | Full support |
| macOS | Apple Silicon | Native ARM64 build |
| Windows | x64 | Requires Administrator privileges |
| Windows | ARM64 | Native ARM64, requires Administrator privileges |
| Linux | x64 | Uses UDisks2/polkit for elevated device access |
| Linux | ARM64 | Native ARM64 build |

### Supported Languages

English, Italian, German, French, Spanish, Portuguese, Portuguese (Brazil), Dutch, Polish, Russian, Chinese, Japanese, Korean, Ukrainian, Turkish, Slovenian, Swedish, Croatian, Greek, Serbian. Translation files live in [`src/locales/`](src/locales/) and are kept in parity with `en.json`.

## Tech Stack

Armbian Imager is a [Tauri 2](https://tauri.app) application.

- **Frontend:** TypeScript + React 19, built with Vite 8, internationalized via `i18next` / `react-i18next`, icons from `lucide-react`. Linted with ESLint (flat config, `typescript-eslint`).
- **Backend:** Rust (edition 2021, MSRV 1.90) with `tokio`, `reqwest` (rustls), and Tauri plugins (`shell`, `dialog`, `updater`, `process`, `store`). Multi-threaded decompression via `lzma-rust2`, `xz2`, `bzip2`, `flate2`, and `zstd`.
- **Platform integration:** `udisks2` + `zbus` on Linux, `core-foundation` on macOS, `windows-sys` on Windows.
- **QDL / EDL flashing:** `qdl` (from `qualcomm/qdlrs`) with `nusb`.
- **Workspace crate:** [`crates/armbian-write-conf`](crates/armbian-write-conf/) — writes a first-boot config file into an ext4 rootfs inside a raw disk image (MBR/GPT aware, userspace only), with its own test suite driving `mkfs.ext4`, `debugfs`, and `e2fsck`.

## Repository Layout

```
src/                              React 19 frontend (TSX, CSS, locales, assets)
├── components/                   Feature-grouped React components
├── hooks/                        Custom React hooks (Tauri IPC, async, UI)
├── config/                       Static configuration (boards, i18n, filters)
├── contexts/                     Theme, motion, update contexts
├── locales/                      20 language JSON files
├── styles/                       CSS modules
└── utils/                        Shared helpers

src-tauri/                        Rust backend (Tauri)
├── src/
│   ├── commands/                 Tauri IPC command handlers
│   ├── flash/                    Per-OS flashing (linux, macos, windows) + verify
│   ├── devices/                  Removable device enumeration per OS
│   ├── qdl/                      Qualcomm EDL flashing pipeline
│   ├── dev_scenarios/            Debug-only hardware emulator
│   ├── images/, config/, utils/, logging/, paste/
│   └── main.rs
├── capabilities/                 Tauri capability manifests
├── icons/                        App icons (desktop, iOS, Android)
├── tauri.conf.json               Tauri configuration (prod / debug / dev variants)
└── Cargo.toml

crates/armbian-write-conf/        Workspace crate: ext4 first-boot config writer
scripts/
├── locales/                      Locale parity check and AI sync
└── setup/                        Dev environment installers (Linux/macOS/Windows)
public/                           Static assets copied by Vite
.github/                          Issue templates, labels, dependabot, workflows
```

## Development

Full setup instructions, platform prerequisites, build scripts, and architectural notes live in [DEVELOPMENT.md](DEVELOPMENT.md).

Quick start:

```bash
git clone https://github.com/armbian/imager.git && cd imager
bash scripts/setup/install.sh
npm install
npm run tauri:dev
```

Common scripts from `package.json`:

| Command | Description |
|---------|-------------|
| `npm run dev` | Vite frontend dev server |
| `npm run tauri:dev` | Full app with hot reload (frontend + Rust) |
| `npm run build` | Production frontend build (`tsc -b && vite build`) |
| `npm run tauri:build` | Production distributable |
| `npm run tauri:build:dev` | Debug build (includes dev scenarios panel) |
| `npm run lint` | Run ESLint |
| `npm run clean` | Remove `node_modules`, `dist`, `src-tauri/target` |

Before opening a pull request, run the same checks CI runs:

```bash
npm run lint
npx tsc --noEmit
cd src-tauri && cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings
```

## Continuous Integration

Build, lint, release, PR test builds, label sync, locale auto-translation and housekeeping all run in GitHub Actions. For a live overview of workflows and their status in this repository, see:

<https://actions.armbian.com/?repo=imager>

## Contributing

Bug reports, feature requests, fixes, and translations are all welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for the workflow (branch naming, Conventional Commits, locale parity requirements) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) for community expectations.

## Why We Sign Our Code

Downloading software shouldn't take a leap of faith. Every Windows release is cryptographically signed, so you can confirm the binary is exactly what we built and hasn't been tampered with on the way to you.

This is possible thanks to [SignPath Foundation](https://signpath.org?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager), which gives free code signing certificates to open-source projects, and [SignPath.io](https://signpath.io?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager) for the signing infrastructure.

## License

Armbian Imager is distributed under the GNU General Public License, either version 2 or (at your option) any later version. Version 2 is the floor, so the terms stay compatible with the [Armbian build framework](https://github.com/armbian/build).

SPDX-License-Identifier: `GPL-2.0-or-later`

The full text is in [LICENSE](LICENSE). A few bundled components keep their own terms: the `armbian-write-conf` crate and its vendored `armbian-ext4fs` fork are `MIT`, and the language flag graphics from [Twemoji](https://github.com/jdecked/twemoji) are `CC-BY-4.0`. Per-file details are in [`src-tauri/packaging/copyright`](src-tauri/packaging/copyright).

---

<p align="center">
  <sub>Made with ❤️ by the Armbian community</sub>
</p>
