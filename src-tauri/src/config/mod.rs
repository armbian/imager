// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

//! Centralized hard-coded values, URLs, and configuration options.
//! Allows dead_code: some consts are only referenced under platform cfg blocks.

#![allow(dead_code)]

/// Application metadata
pub mod app {
    /// Application name used for cache directories
    pub const NAME: &str = "armbian-imager";

    /// User agent for HTTP requests
    pub const USER_AGENT: &str = "Armbian-Imager/1.0";

    /// Settings store shared with the frontend (tauri-plugin-store)
    pub const SETTINGS_STORE: &str = "settings.json";
    pub const SETTINGS_OPENER: &str = "armbian-settings-opener";

    /// Settings key unlocking internal/system disks as flash targets
    pub const SETTING_ALLOW_SYSTEM_DEVICES: &str = "allow_system_devices";
}

/// API endpoints and URLs
pub mod urls {
    const API_BASE_DEFAULT: &str = "https://api.armbian.com/api/v1";

    /// Armbian REST API base. Overridable at runtime via `ARMBIAN_API_BASE` so a
    /// dev/test build can be pointed at a local API without a rebuild.
    pub fn api_base() -> String {
        std::env::var("ARMBIAN_API_BASE").unwrap_or_else(|_| API_BASE_DEFAULT.to_string())
    }

    /// The only links the app hands to the system browser
    pub const WEB_SCHEMES: [&str; 2] = ["http", "https"];

    /// Health check endpoint (no auth required)
    pub fn health() -> String {
        format!("{}/health", api_base())
    }

    /// Base URL for board images (api.armbian.com/api/v1/images/boards/{size}/{slug}.png)
    pub const BOARD_IMAGES_BASE: &str = "https://api.armbian.com/api/v1/images/boards/";

    /// Default image size for board photos (480px width, natural aspect ratio)
    pub const BOARD_IMAGE_SIZE: &str = "480";

    /// Base URL for vendor logos (api.armbian.com/api/v1/images/vendors/{size}/{slug}.png)
    pub const VENDOR_IMAGES_BASE: &str = "https://api.armbian.com/api/v1/images/vendors/480/";

    /// Base URL for QDL firehose loaders / provisioning XML, served by the API blob
    /// proxy ({base}{family}/{path}). Follows `api_base` so it routes locally in dev.
    pub fn qdl_blob_base() -> String {
        format!("{}/qdl/blob/", api_base())
    }
}

/// Download and decompression settings
pub mod download {
    /// Decompression buffer size (8 MB)
    pub const DECOMPRESS_BUFFER_SIZE: usize = 8 * 1024 * 1024;

    /// Chunk size for streaming writes (4 MB)
    pub const CHUNK_SIZE: usize = 4 * 1024 * 1024;

    /// Part of the memory left on the computer that the xz threads may take: half stays to the other programs
    pub const XZ_MEMORY_SHARE: u64 = 2;

    /// Under this only one block of a catalog image fits: no time is gained and the memory is spent
    pub const XZ_MEMORY_WORTH_IT: u64 = 400 * 1024 * 1024;

    /// Longest xz index read to know the size of an image: a catalog image needs a few kilobytes
    pub const XZ_INDEX_MAX_BYTES: u64 = 1024 * 1024;

    /// ERROR_ACCESS_DENIED and ERROR_SHARING_VIOLATION: on Windows another program, such as an antivirus, holds the file
    pub const FILE_BUSY_ERRORS: [i32; 2] = [5, 32];

    /// How often and how many times such a rename is tried, 5 seconds in all
    pub const RENAME_RETRY_MS: u64 = 250;
    pub const RENAME_ATTEMPTS: u32 = 20;
}

/// Flash operation settings
pub mod flash {
    /// Write chunk size (4 MB)
    pub const CHUNK_SIZE: usize = 4 * 1024 * 1024;

    /// Smallest logical sector size accepted for a raw device write (bytes)
    pub const MIN_SECTOR_SIZE: usize = 512;

    /// Largest logical sector size accepted for a raw device write (bytes)
    pub const MAX_SECTOR_SIZE: usize = 8192;

    /// Quick erase size - zeros written before flashing (10 MB)
    pub const QUICK_ERASE_SIZE: usize = 10 * 1024 * 1024;

    /// Erase chunk size (1 MB)
    pub const ERASE_CHUNK_SIZE: usize = 1024 * 1024;

    /// Delay after unmount before writing (milliseconds)
    pub const UNMOUNT_DELAY_MS: u64 = 500;

    /// How long a volume in use is retried before the flash stops (milliseconds)
    pub const LOCK_TIMEOUT_MS: u64 = 15_000;

    pub const LOCK_RETRY_INTERVAL_MS: u64 = 100;

    /// Path prefix reserved for simulated devices; never a valid write target
    pub const SIMULATED_DEVICE_PREFIX: &str = "devsim://";

    /// Extra scans when the chosen device is missing: one can miss a disk for a moment. Twin in TARGET_RESCAN, src/config/constants.ts
    pub const TARGET_RESCAN_RETRIES: u32 = 3;

    /// Milliseconds between them. Twin in the same place
    pub const TARGET_RESCAN_INTERVAL_MS: u64 = 100;

    /// A TAR archive is extracted into `<pid>.` and this, in the QDL temp dir
    pub const QDL_EXTRACT_DIR: &str = "qdl-extract";

    /// USB read timeouts (10 s each in the qdl crate) before a board that owes an answer counts as lost: 120 s, as in Qualcomm's tools
    pub const QDL_SILENT_READS: u32 = 12;

    /// Most the USB writer of the qdl crate takes in one write
    pub const QDL_MAX_BLOCK_BYTES: usize = 1024 * 1024;

    /// Image data in one write command. A cancel waits for the end of it: a board stopped halfway takes no command until it loses power
    pub const QDL_PIECE_BYTES: usize = 32 * 1024 * 1024;

    /// Detail behind the [CANCELLED] tag a block-device flash returns once the user cancelled it
    pub const CANCELLED_ERROR: &str = "Flash cancelled";

    /// Detail behind the [FLASH_BUSY] tag when the previous flash is still running after BUSY_WAIT_SECS
    pub const BUSY_ERROR: &str = "The previous flash is still finishing; try again shortly";

    /// Wait for the previous flash, and the poll interval
    pub const BUSY_WAIT_SECS: u64 = 120;
    pub const BUSY_POLL_MS: u64 = 100;

    /// `prep_stage` values; twin of `FLASH_PREP_STAGE` in src/config/constants.ts
    pub const PREP_STAGE_DECOMPRESSING: &str = "decompressing";
    pub const PREP_STAGE_EXTRACTING: &str = "extracting";
    pub const PREP_STAGE_COPYING: &str = "copying";
    pub const PREP_STAGE_APPLYING_PROFILE: &str = "applying_profile";
    pub const PREP_STAGE_FETCHING_KEYS: &str = "fetching_keys";

    /// How often a cancel is looked for while the SSH keys download
    pub const CANCEL_POLL_MS: u64 = 100;
}

/// First-boot autoconfig preset injection
pub mod autoconfig {
    /// Where the preset lands in the rootfs; Armbian's first login sources it
    pub const PRESET_PATH: &str = "/root/.not_logged_in_yet";

    /// The preset on the boot partition; armbian-boot-preset.service moves it into PRESET_PATH at boot
    pub const BOOT_PRESET_NAME: &str = "armbian-preset.conf";
    /// On the boot partition of images that read BOOT_PRESET_NAME there (armbian/build#11678)
    pub const BOOT_PRESET_SUPPORTED: &str = "armbian-preset.supported";

    /// Script that consumes the preset on first boot; a custom image without it cannot take a profile
    pub const FIRSTLOGIN_MARKER: &str = "/usr/lib/armbian/armbian-firstlogin";

    /// Cache subdirectory of every working copy, named by the releases that made one only for a profile
    pub const TEMP_DIR: &str = "autoconfig-temp";

    /// Unix modes of that directory and of each copy: they hold the preset, passwords included
    pub const DIR_MODE: u32 = 0o700;
    pub const FILE_MODE: u32 = 0o600;

    /// Root's SSH directory and key file, written at flash time instead of a PRESET_ROOT_KEY fetch at first boot
    pub const ROOT_SSH_DIR: &str = "/root/.ssh";
    pub const ROOT_AUTHORIZED_KEYS: &str = "/root/.ssh/authorized_keys";

    /// Root-only file holding the first user's keys; first login copies it through PRESET_USER_KEY
    pub const USER_KEYS_FILE: &str = "/root/.imager-user-authorized-keys";
    pub const USER_KEYS_URL_SCHEME: &str = "file://";

    /// Account names in the key-fetch log lines and error messages
    pub const KEYS_ACCOUNT_ROOT: &str = "root";
    pub const KEYS_ACCOUNT_USER: &str = "user";

    /// In-image modes and owner (root) of the SSH directory, the key files and the preset
    pub const IMAGE_DIR_MODE: u16 = 0o700;
    pub const IMAGE_FILE_MODE: u16 = 0o600;
    pub const IMAGE_ROOT_ID: u32 = 0;

    /// Account databases a preset user name must not collide with
    pub const PASSWD_PATH: &str = "/etc/passwd";
    pub const GROUP_PATH: &str = "/etc/group";

    /// Largest file read from an image to check it: the account databases and the first-login script
    pub const IMAGE_FILE_MAX_BYTES: u64 = 1024 * 1024;

    /// UID_MIN and UID_MAX of login.defs, the accounts first login reuses
    pub const FIRSTLOGIN_UID_MIN: u32 = 1000;
    pub const FIRSTLOGIN_UID_MAX: u32 = 60000;

    /// Found in the first-login script from 26.11 on, not in 26.08: what it does with a name, a Wi-Fi key and a UID
    pub const FIRSTLOGIN_NAME_RULE: &str = "[a-zA-Z0-9_-]*$";
    pub const FIRSTLOGIN_KEY_BLOCK: &str = r"password: |-\n";
    pub const FIRSTLOGIN_UID_CAP: &str = "UID_MAX";

    /// The one account above UID_MIN that a script without UID_MAX does not reuse
    pub const FIRSTLOGIN_IGNORED_USER: &str = "nobody";

    /// The board writes `"NAME":` with nothing after it, and netplan refuses the whole file: this ends the line itself.
    pub const OPEN_WIFI_SUFFIX: &str = r#"": {} #"#;

    pub const WIFI_NAME_MAX: usize = 32;
    pub const WIFI_KEY_MIN: usize = 8;
    pub const WIFI_KEY_MAX: usize = 63;
    pub const WIFI_PSK_HEX_LENGTH: usize = 64;

    /// Longest user name accepted; twin of AUTOCONFIG.USER_NAME_MAX in src/config/constants.ts
    pub const USER_NAME_MAX_CHARS: usize = 32;

    /// Written when neither the profile nor the host gives a usable locale (Armbian build default)
    pub const DEFAULT_LOCALE: &str = "en_US.UTF-8";
    pub const LOCALE_SUFFIX: &str = ".UTF-8";

    /// The one glibc variant that is not UTF-8
    pub const LOCALE_EURO_VARIANT: &str = "euro";

    /// UTF-8 names in localedata/SUPPORTED of glibc 2.36 (Debian 12); the first of a language is its main locale
    pub const GLIBC_UTF8_LOCALES: &str = include_str!("glibc_utf8_locales.txt");
}

/// Log file management settings
pub mod log_files {
    use time::format_description::StaticFormatDescription;
    use time::macros::format_description;

    /// Maximum number of log files to retain (oldest are deleted)
    pub const MAX_LOG_FILES: usize = 10;

    pub const FILE_NAME_TIME: StaticFormatDescription =
        format_description!("[year][month][day]_[hour][minute][second]");

    pub const SHORT_TIME: StaticFormatDescription = format_description!("[hour]:[minute]:[second]");

    pub const FULL_TIME: StaticFormatDescription =
        format_description!("[year]-[month]-[day] [hour]:[minute]:[second]");

    pub const PRECISE_TIME: StaticFormatDescription =
        format_description!("[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:3]");
}

/// Progress logging intervals
pub mod logging {
    /// SHA256 calculation buffer size
    pub const SHA_BUFFER_SIZE: usize = 8192;

    /// Download progress log interval (MB)
    pub const DOWNLOAD_LOG_INTERVAL_MB: u64 = 10;

    /// Write progress log interval (MB)
    pub const WRITE_LOG_INTERVAL_MB: u64 = 512;

    /// Decompression progress log interval (MB)
    pub const DECOMPRESS_LOG_INTERVAL_MB: u64 = 100;

    /// Linux sync interval for flush operations
    pub const LINUX_SYNC_INTERVAL: u64 = 32 * 1024 * 1024;
}

/// Log paste service settings
pub mod paste {
    /// Maximum log file size to upload (5 MB)
    pub const MAX_LOG_SIZE: u64 = 5 * 1024 * 1024;

    /// Maximum log lines to process
    pub const MAX_LOG_LINES: usize = 10_000;

    /// Upload timeout in seconds
    pub const UPLOAD_TIMEOUT_SECS: u64 = 30;
}

/// HTTP client settings
pub mod http {
    /// Connection timeout in seconds
    pub const CONNECT_TIMEOUT_SECS: u64 = 30;

    /// Request timeout in seconds
    pub const REQUEST_TIMEOUT_SECS: u64 = 300;

    /// Short timeout for quick requests like board info (10 seconds)
    pub const SHORT_TIMEOUT_SECS: u64 = 10;

    /// Client identification header name for the Armbian REST API
    pub const CLIENT_HEADER_NAME: &str = "X-Armbian-Client";

    /// Client identification header value for the Armbian Imager
    pub const CLIENT_HEADER_VALUE: &str = "armbian-imager";
}

pub mod releases {
    pub const API_BASE: &str = "https://api.github.com/repos/armbian/imager/releases/tags/";
    pub const DOWNLOAD_BASE: &str = "https://github.com/armbian/imager/releases/download/";

    /// The picture at the top of the notes: a file attached to the release under this name
    pub const COVER_FILE: &str = "cover.png";
    pub const COVER_MAX_BYTES: usize = 5 * 1024 * 1024;
}

/// Public SSH key lookup behind a profile's key source (PRESET_USER_KEY / PRESET_ROOT_KEY)
pub mod ssh_keys {
    /// Keys URLs are {base}{username}{KEYS_SUFFIX}
    pub const GITHUB_KEYS_BASE: &str = "https://github.com/";
    pub const KEYS_SUFFIX: &str = ".keys";

    pub const GITHUB_USERNAME_MAX_CHARS: usize = 39;
    pub const URL_MAX_CHARS: usize = 2048;

    /// The only scheme accepted for a link and for every redirect hop
    pub const REQUIRED_SCHEME: &str = "https";

    pub const TIMEOUT_SECS: u64 = 8;
    pub const MAX_REDIRECTS: usize = 3;

    /// Response bodies above this are refused, not truncated
    pub const MAX_BODY_BYTES: usize = 64 * 1024;

    /// Keys listed in a lookup result; the total still counts every valid key
    pub const MAX_KEYS: usize = 50;

    pub const COMMENT_MAX_CHARS: usize = 100;

    /// Accepted OpenSSH public key types and the label `ssh-keygen -l` prints for each
    pub const KEY_TYPES: &[(&str, &str)] = &[
        ("ssh-ed25519", "ED25519"),
        ("ssh-rsa", "RSA"),
        ("ecdsa-sha2-nistp256", "ECDSA"),
        ("ecdsa-sha2-nistp384", "ECDSA"),
        ("ecdsa-sha2-nistp521", "ECDSA"),
        ("sk-ssh-ed25519@openssh.com", "ED25519-SK"),
        ("sk-ecdsa-sha2-nistp256@openssh.com", "ECDSA-SK"),
    ];

    pub const ED25519_PUBLIC_KEY_BYTES: usize = 32;
    pub const ECDSA_UNCOMPRESSED_POINT: u8 = 4;
    pub const ECDSA_P256_POINT_BYTES: usize = 65;
    pub const ECDSA_P384_POINT_BYTES: usize = 97;
    pub const ECDSA_P521_POINT_BYTES: usize = 133;

    /// Prefix of the fingerprint string, as ssh-keygen prints it
    pub const FINGERPRINT_PREFIX: &str = "SHA256:";
}

/// Image filtering constants
pub mod images {
    /// Filter value for empty preinstalled application
    pub const EMPTY_FILTER: &str = "__EMPTY__";

    /// Temporary download file suffix
    pub const DOWNLOAD_SUFFIX: &str = ".downloading";

    /// What `unpacker` opens. Twin of COMPRESSION_EXTS in src/utils/index.ts
    pub const COMPRESSED_EXTENSIONS: &[&str] = &["xz", "gz", "gzip", "bz2", "zst", "zstd"];

    /// The one compressed form a download is kept in and may be deleted for when damaged
    pub const CACHED_ARCHIVE_EXT: &str = ".xz";

    /// Extension of an image that releases up to 2.6.0 kept unpacked in the cache
    pub const CACHED_IMAGE_EXT: &str = ".img";

    /// Longest cache file name accepted, leaving room for a process id and DOWNLOAD_SUFFIX under the usual 255-byte limit
    pub const MAX_FILE_NAME_LEN: usize = 200;

    /// Windows device names refused as a file stem (before the first dot), compared case-insensitively
    pub const RESERVED_DEVICE_NAMES: &[&str] = &[
        "CON",
        "PRN",
        "AUX",
        "NUL",
        "COM0",
        "COM1",
        "COM2",
        "COM3",
        "COM4",
        "COM5",
        "COM6",
        "COM7",
        "COM8",
        "COM9",
        "COM\u{b9}",
        "COM\u{b2}",
        "COM\u{b3}",
        "LPT0",
        "LPT1",
        "LPT2",
        "LPT3",
        "LPT4",
        "LPT5",
        "LPT6",
        "LPT7",
        "LPT8",
        "LPT9",
        "LPT\u{b9}",
        "LPT\u{b2}",
        "LPT\u{b3}",
    ];

    /// Raw disk image extension; only these custom images are probed for the first-login marker
    pub const RAW_IMAGE_EXTENSION: &str = ".img";

    /// Custom image names that can take a profile without a board match (lowercase suffixes)
    pub const AUTOCONFIG_CUSTOM_EXTENSIONS: &[&str] = &[".img", ".img.xz", ".iso"];
}

/// Cache management settings
pub mod cache {
    /// Default maximum cache size (20 GB)
    pub const DEFAULT_MAX_SIZE: u64 = 20 * 1024 * 1024 * 1024;

    /// A temp leftover with no live owner pid is removed at startup once older than this
    pub const STALE_TEMP_SECS: u64 = 12 * 60 * 60;

    /// Marker in the app cache root: the one-time purge of UFS images tainted by issue #196 ran
    pub const UFS_PRESET_PURGE_MARKER: &str = ".ufs-preset-purge-done";
}

/// The exit codes have their twins in packaging/allow-edl-access.sh and ask-edl-access.sh
#[cfg(target_os = "linux")]
pub mod edl_access {
    pub const USB_NODES: &str = "/dev/bus/usb";
    pub const OWN_RULE: &str = "/etc/udev/rules.d/70-armbian-imager-edl.rules";
    pub const PACKAGED_RULES: [&str; 2] = [
        "/usr/lib/udev/rules.d/70-armbian-imager-edl.rules",
        "/lib/udev/rules.d/70-armbian-imager-edl.rules",
    ];
    pub const RULE_MARKER: &str = "# Installed by Armbian Imager:";

    /// Answers of pkcheck, after the 20 that ask-edl-access.sh adds
    pub const NOT_AUTHORIZED: i32 = 21;
    pub const DISMISSED: i32 = 23;
    pub const SCRIPT_FOREIGN_FILE: i32 = 3;
    pub const SCRIPT_NOT_WRITTEN: i32 = 4;
    pub const SCRIPT_NOT_LOADED: i32 = 5;

    pub const POLL_MS: u64 = 100;
    pub const SETTLE_MS: u64 = 500;
    pub const GRANT_WAIT_SECS: u64 = 5;
}

pub mod devices {
    pub const WINDOWS_GEOMETRY_BUFFER_SIZE: usize = 256;
    /// Each device plugged in while Windows lists them costs one more try
    #[cfg(target_os = "windows")]
    pub const DEVICE_LIST_ATTEMPTS: usize = 5;

    #[cfg(debug_assertions)]
    pub const BUS_SD: &str = "SD";
    #[cfg(debug_assertions)]
    pub const BUS_USB: &str = "USB";
    #[cfg(debug_assertions)]
    pub const BUS_NVME: &str = "NVMe";
    #[cfg(debug_assertions)]
    pub const BUS_SATA: &str = "SATA";
    #[cfg(debug_assertions)]
    pub const BUS_SAS: &str = "SAS";
    #[cfg(debug_assertions)]
    pub const BUS_TYPES: [&str; 5] = [BUS_SD, BUS_USB, BUS_NVME, BUS_SATA, BUS_SAS];
}

/// Dev scenarios emulator
#[cfg(debug_assertions)]
pub mod dev {
    pub const ID_MAX_LEN: usize = 32;
    /// `devsim://edl-*` paths are EDL targets
    pub const EDL_ID_PREFIX: &str = "edl-";
    pub const MAX_FAKE_DEVICES: usize = 16;
    pub const MAX_LABEL_LEN: usize = 128;
    pub const DEFAULT_MODEL: &str = "Simulated disk";
    pub const DEFAULT_EDL_DESCRIPTION: &str = "Simulated Qualcomm EDL device";
    pub const EDL_BUS_ID: &str = "devsim";

    pub const MAX_DELAY_MS: u64 = 10 * 60 * 1000;
    pub const DEFAULT_FAIL_AT_PERCENT: u8 = 40;
    pub const MAX_FAIL_AT_PERCENT: u8 = 99;
    pub const DEFAULT_WRITE_MB_PER_SEC: u32 = 200;
    pub const DEFAULT_VERIFY_MB_PER_SEC: u32 = 400;
    pub const MAX_MB_PER_SEC: u32 = 10_000;
    pub const DEFAULT_API_DELAY_MS: u64 = 3_000;
    pub const DEFAULT_DOWNLOAD_KB_PER_SEC: u32 = 512;
    pub const MAX_DOWNLOAD_KB_PER_SEC: u32 = 1_000_000;

    pub const SIM_TICK_MS: u64 = 100;
    pub const SIM_SECTOR_SIZE: u64 = 512;
    pub const SIM_EXPECTED_SHA: &str =
        "0000000000000000000000000000000000000000000000000000000000000000";
    pub const QDL_STAGE_MS: u64 = 400;
    pub const QDL_SIM_PARTITIONS: [&str; 3] = ["boot", "dtb", "rootfs"];

    pub const TEST_IMAGE_DIR: &str = "dev-test-images";
    /// Generated test image name: `<prefix><size><unit>[<unaligned>]<ext>`
    pub const TEST_IMAGE_PREFIX: &str = "devsim-test-";
    pub const TEST_IMAGE_SIZE_UNIT: &str = "mb";
    pub const TEST_IMAGE_UNALIGNED: &str = "-unaligned";
    pub const TEST_IMAGE_EXT: &str = ".img";
    pub const MAX_TEST_IMAGE_MB: u64 = 32 * 1024;
    pub const UNALIGNED_TAIL_BYTES: u64 = 300;
    pub const TEST_PATTERN_BYTES: u64 = 1024 * 1024;

    pub const VDISK_DIR: &str = "dev-vdisks";
    pub const VDISK_SUFFIX: &str = ".vdisk.img";
    pub const MAX_VDISK_MB: u64 = 32 * 1024;
    pub const VDISK_MODEL: &str = "Virtual disk (file)";
    pub const VDISK_UNSUPPORTED: &str = "Virtual disks are only supported on macOS";

    /// As real cards report them
    pub const PRESET_SD_32G_BYTES: u64 = 31_914_983_424;
    pub const PRESET_SD_8G_BYTES: u64 = 7_948_206_080;
    pub const PRESET_SD_1G_BYTES: u64 = 1_073_741_824;
    pub const PRESET_USB_16G_BYTES: u64 = 15_745_024_000;
    pub const PRESET_NVME_512G_BYTES: u64 = 512_110_190_592;
    pub const PRESET_HOT_PLUG_APPEAR_MS: u64 = 4_000;
    pub const PRESET_HOT_PLUG_DISAPPEAR_MS: u64 = 8_000;
    pub const PRESET_AUTH_DENIED_DELAY_MS: u64 = 1_500;
    pub const EDL_PASSWORD_DELAY_MS: u64 = 1_500;
    pub const PRESET_SLOW_WRITE_MB_PER_SEC: u32 = 4;
    pub const PRESET_SLOW_VERIFY_MB_PER_SEC: u32 = 8;
    pub const PRESET_SLOW_DOWNLOAD_KB_PER_SEC: u32 = 256;
}
