<div align="center">

<picture><source media="(prefers-color-scheme: dark) and (min-width: 601px)" srcset=".github/images/hero-dark.webp"><source media="(prefers-color-scheme: dark)" srcset=".github/images/phone-dark.webp"><source media="(max-width: 600px)" srcset=".github/images/phone-light.webp"><img src=".github/images/hero-light.webp" width="820" alt="Armbian Imager. Your board, running Armbian. Imager finds the right image, writes it, and checks it for you."></picture>

<a href="https://github.com/armbian/imager/releases/latest"><picture><source media="(prefers-color-scheme: dark) and (min-width: 601px)" srcset=".github/images/download-dark.webp"><source media="(prefers-color-scheme: dark)" srcset=".github/images/downphone-dark.webp"><source media="(max-width: 600px)" srcset=".github/images/downphone-light.webp"><img src=".github/images/download-light.webp" width="794" alt="Download Armbian Imager. Windows: Intel, AMD, ARM. macOS: Apple Silicon, Intel. Linux: Intel, AMD, ARM."></picture></a>

</div>

<p align="center">
<a href="https://www.armbian.com">Armbian</a> is Linux built for single-board computers.<br>
Imager is the free, official app that writes it to an SD card, a USB drive, or the board itself.
</p>

## How it works

<div align="center">

<picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/step12-dark.webp"><img src=".github/images/step12-light.webp" width="406" alt="1. Your board. Pick the maker, then find your board by its photo. 2. Your image. Desktop or minimal, one with an app inside, or your own file. Shown: Debian, Ubuntu, Home Assistant, Kali."></picture> <picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/step34-dark.webp"><img src=".github/images/step34-light.webp" width="406" alt="3. Your storage. An SD card, a USB drive, or a board over USB. What is on it gets erased. 4. Flash. The app writes the image, reads it back, and says when it is done."></picture>

</div>

## What you get

<div align="center">

<picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/boards-dark.webp"><img src=".github/images/boards-light.webp" width="395" alt="More than 400 boards. Each with its photo and support level. You see only the images made for yours."></picture> <picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/boot-dark.webp"><img src=".github/images/boot-light.webp" width="395" alt="Set up before it starts. Save the user, Wi-Fi, and SSH keys in a profile. No screen or keyboard needed."></picture>
<picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/safe-dark.webp"><img src=".github/images/safe-light.webp" width="395" alt="Your disks are safe. The ones in your computer are hidden. You confirm name and size before writing."></picture> <picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/usb-dark.webp"><img src=".github/images/usb-light.webp" width="395" alt="Qualcomm over USB. Dragon Q6A, UNO Q, and others are written straight to their own storage."></picture>
<picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/cache-dark.webp"><img src=".github/images/cache-light.webp" width="395" alt="No second download. Images stay on your computer, so writing one again starts sooner."></picture> <picture><source media="(prefers-color-scheme: dark)" srcset=".github/images/lang-dark.webp"><img src=".github/images/lang-light.webp" width="395" alt="Speaks your language. 20 languages, chosen from your system, in a light and a dark theme."></picture>

</div>

## What people say

> "It's super easy to write an operating system... I'm always happy when an Armbian version comes out because you've got more stability and much more compatibility."<br>[leepspvideo](https://www.youtube.com/watch?v=vUvGD2GSALI)

> "A proper multi-platform desktop app that actually works, which is rarer than you'd think."<br>[Bruno Verachten](https://www.linkedin.com/pulse/adding-risc-v-support-armbian-imager-tale-qemu-tauri-deja-verachten-86fxe), Senior Developer Relations Engineer

> "The Upcoming Armbian Imager Tool is a Godsend for Non-Raspberry Pi SBC Owners"<br>[Sourav Rudra](https://itsfoss.com/news/armbian-imager-quietly-debuts/), It's FOSS

> "What a fantastic tool for getting people started with a non Raspberry PI"<br>[Interfacing Linux](https://www.youtube.com/watch?v=RAxQebKsnuc)

> "According to Armbian, this results in less RAM and storage usage and a faster experience."<br>[Jordan Gloor](https://www.howtogeek.com/armbians-raspberry-pi-imager-alternative-is-here/), How-To Geek

## Get help

- **Not sure which file to download:** `x64` and `amd64` are for Intel and AMD computers, `arm64` and `aarch64` for ARM ones, Apple Silicon Macs included.
- **Writing a Qualcomm board over USB:** the app doesn't read these back after writing. On Windows, install [Qualcomm's USB driver](https://github.com/qualcomm/qcom-usb-userspace-drivers/releases/latest) first. On Linux, the `.deb` gives you access to the board and the AppImage asks for your password once. To do it by hand, copy [this rule](src-tauri/packaging/70-armbian-imager-edl.rules) to `/etc/udev/rules.d/` and plug the board in again. Delete it to undo.
- **A question about your board or Armbian:** ask on the [forum](https://forum.armbian.com/).
- **Something wrong in the app:** [open an issue](https://github.com/armbian/imager/issues/new/choose) and attach the log link from Settings > About and support.
- **You want to help:** [CONTRIBUTING.md](CONTRIBUTING.md) says where to start, and [DEVELOPMENT.md](DEVELOPMENT.md) how to build the app.

## Privacy

Armbian Imager has no accounts and no analytics. It contacts Armbian's servers for boards, images, and tips, GitHub for updates, and Google Fonts for its typeface. If a profile uses your SSH keys, it gets them from GitHub, GitLab, or the link you give. Your logs are uploaded only when you ask for it.

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager), certificate by [SignPath Foundation](https://signpath.org?utm_source=foundation&utm_medium=github&utm_campaign=armbian-imager). It covers the Windows files. The macOS app is signed and notarized with Apple.

- Committers and reviewers: [Armbian members](https://github.com/orgs/armbian/people)
- Approvers: [Armbian owners](https://github.com/orgs/armbian/people?query=role%3Aowner)

## License

[GPL-2.0-or-later](LICENSE). The `armbian-write-conf` crate and its `armbian-ext4fs` fork are MIT, and the [Twemoji](https://github.com/jdecked/twemoji) flags are CC-BY-4.0. [Details for each file](src-tauri/packaging/copyright).
