// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

/** Application constants and configuration values */

/** Keeps two words on one line */
export const NBSP = '\u00a0';

/** The `qdl_stage` values that are not the write of the image; twins of qdl::STAGE_* in Rust */
export const QDL_STAGE = {
  CONNECTING: 'connecting',
  SAHARA: 'sahara',
  CONFIGURING: 'configuring',
  PROVISIONING: 'provisioning',
  RESETTING: 'resetting',
  COMPLETE: 'complete',
} as const;

/** Polling intervals in milliseconds */
export const POLLING = {
  DEVICE_CHECK: 2000,
  DOWNLOAD_PROGRESS: 250,
  FLASH_PROGRESS: 250,
  CONNECTIVITY_CHECK: 30000,
} as const;

/** What it takes to say the time left of a phase, and how far the estimate moves before its words do */
export const TIME_LEFT = {
  MINUTE_MS: 60000,
  HOUR_MS: 3600000,
  /** The speed is that of the last seconds, or of a share of the time left when that is longer: a long phase would tremble */
  WINDOW_MS: 20000,
  WINDOW_SHARE: 0.2,
  /** Linux counts 32 MiB at a time, 16 seconds apart on a slow card: with fewer changes nobody knows the rhythm */
  MIN_CHANGES: 3,
  MIN_DATA_MS: 5000,
  /** A wait this long before the first words can hide the rhythm */
  START_MS: 2000,
  /** A count has stopped when it stays still for this long and for this many times its longest gap */
  SILENCE_MS: 5000,
  SILENCE_RATIO: 3,
  /** Longer words wait for the estimate to pass their edge by the greater of these two, shorter ones for less */
  UP_MS: 15000,
  UP_SHARE: 0.1,
  DOWN_MS: 10000,
} as const;

export type DeviceType = 'system' | 'sd' | 'usb' | 'sata' | 'sas' | 'nvme' | 'hdd';

const GITHUB = 'https://github.com';
const GITHUB_REPO = `${GITHUB}/armbian/imager`;

/** The reference of an error, read aloud or copied by hand: no letter or digit that looks like another */
export const ERROR_REFERENCE = {
  ALPHABET: '23456789ABCDEFGHJKMNPQRSTVWXYZ',
  LENGTH: 6,
} as const;

/** They open pull requests, and the release notes name only people */
export const RELEASE_BOTS: readonly string[] = ['dependabot', 'github-actions', 'renovate'];

export const LINKS = {
  GITHUB,
  GITHUB_REPO,
  ISSUES: `${GITHUB_REPO}/issues`,
  RELEASES: `${GITHUB_REPO}/releases`,
  LATEST_RELEASE: `${GITHUB_REPO}/releases/latest`,
  DOCS: 'https://docs.armbian.com',
  FORUM: 'https://forum.armbian.com',
  MOTD: 'https://github.armbian.com/featured.json',
  WEBSITE: 'https://www.armbian.com',
  DONATE: 'https://www.armbian.com/donate',
  QUALCOMM_WINDOWS_DRIVER: 'https://github.com/qualcomm/qcom-usb-userspace-drivers/releases/latest',
  QUALCOMM_LINUX_ACCESS: `${GITHUB_REPO}#get-help`,
} as const;

/** A scan can miss a disk for a moment. Twins of TARGET_RESCAN_RETRIES and TARGET_RESCAN_INTERVAL_MS in src-tauri/src/config/mod.rs */
export const TARGET_RESCAN = { RETRIES: 3, INTERVAL_MS: 100 } as const;

/** Timing constants in milliseconds */
export const TIMING = {
  MOTD_ROTATION: 30000,
  COPIED_NOTIFICATION: 2000,
  /** An error stays longer: it has something to do in it */
  TOAST_DURATION: { success: 3000, error: 6000 },
  COVERFLOW_ADVANCE: 3600,
  /** Minimum time a Retry stays busy, long enough for the lit scene and a fast failure to read as a new attempt */
  RETRY_MIN_BUSY: 1200,
  /** After a failed write, how long a card may take to leave the list: a Linux reader looks for it every 2 seconds */
  UNPLUG_WAIT: 3000,
  /** How long a cancelled write may take to answer: a slow card still has up to 32 MiB to write */
  CANCEL_WAIT: 30000,
  /** The buttons of the end come up where Cancel was: a double click must not press both */
  DOUBLE_PRESS: 500,
} as const;

const UPDATER_TITLE_KEY = {
  available: 'updates:available.title',
  downloading: 'updates:downloading.title',
  ready: 'updates:ready.title',
  installing: 'updates:ready.title',
  error: 'updates:failed.title',
} as const;

export const UPDATER = {
  /** The plugin reports one event per network chunk; state follows at most this often */
  PROGRESS_FLUSH_MS: 100,
  NOT_IN_APPLICATIONS_KEY: 'updates:failed.location',
  TITLE_KEY: UPDATER_TITLE_KEY,
  ANNOUNCE_KEY: { ...UPDATER_TITLE_KEY, installing: 'updates:actions.restarting' },
} as const;

export type UpdateFailure = 'download' | 'install' | 'relaunch';

export const ZERO_BYTES_LABEL = '0 B';
export const BYTES_PER_KB = 1024;
export const BYTES_PER_MB = BYTES_PER_KB * BYTES_PER_KB;

export const CACHE = {
  /** Auto-delete a cached image after this many consecutive flash failures */
  MAX_FLASH_FAILURES: 3,
  /** Default maximum cache size: 20 GB */
  DEFAULT_SIZE: 20 * 1024 * 1024 * 1024,
  SIZE_OPTIONS: [
    { value: 5 * 1024 * 1024 * 1024, label: '5 GB' },
    { value: 10 * 1024 * 1024 * 1024, label: '10 GB' },
    { value: 20 * 1024 * 1024 * 1024, label: '20 GB' },
    { value: 50 * 1024 * 1024 * 1024, label: '50 GB' },
    { value: 100 * 1024 * 1024 * 1024, label: '100 GB' },
  ],
  EMPTY_BREAKDOWN: { images: 0, assets: 0, total: 0 },
} as const;

/** Custom DOM events for inter-component communication */
export const EVENTS = {
  MOTD_CHANGED: 'armbian-motd-changed',
  SETTINGS_CHANGED: 'armbian-settings-changed',
  CACHE_IMAGE_REUSE: 'armbian-cache-image-reuse',
  PROFILES_CHANGED: 'armbian-autoconfig-profiles-changed',
  CONNECTIVITY_RECHECK: 'armbian-connectivity-recheck',
} as const;

export const SETTINGS_VIEW = {
  GENERAL: 'general',
  WRITING: 'writing',
  PROFILES: 'profiles',
  DOWNLOADS: 'downloads',
  ABOUT: 'about',
} as const;

/** Storage key prefixes for sessionStorage/localStorage */
export const STORAGE_KEYS = {
  /** Prefix, appended with the image URL */
  FLASH_FAILURE_PREFIX: 'flash_failure_count_',
} as const;

/** Settings store configuration */
export const SETTINGS = {
  FILE: 'settings.json',
  KEYS: {
    THEME: 'theme',
    LANGUAGE: 'language',
    SHOW_MOTD: 'show_motd',
    SHOW_WELCOME: 'show_welcome',
    SHOW_UPDATER_MODAL: 'show_updater_modal',
    DEVELOPER_MODE: 'developer_mode',
    SKIP_VERIFY: 'skip_verify',
    FORCE_OFFLINE: 'force_offline',
    CACHE_ENABLED: 'cache_enabled',
    CACHE_MAX_SIZE: 'cache_max_size',
    ARMBIAN_BOARD_DETECTION: 'armbian_board_detection',
    AUTOCONFIG_PROFILES: 'autoconfig_profiles',
    ALLOW_SYSTEM_DEVICES: 'allow_system_devices',
    REDUCED_MOTION: 'reduced_motion',
  },
  DEFAULTS: {
    THEME: 'auto',
    LANGUAGE: 'en',
    SHOW_MOTD: true,
    SHOW_WELCOME: true,
    SHOW_UPDATER_MODAL: true,
    DEVELOPER_MODE: false,
    SKIP_VERIFY: false,
    FORCE_OFFLINE: false,
    CACHE_ENABLED: true,
    ARMBIAN_BOARD_DETECTION: 'modal',
    AUTOCONFIG_PROFILES: [] as [],
    ALLOW_SYSTEM_DEVICES: false,
    REDUCED_MOTION: 'auto',
  },
  THEME_MODES: {
    LIGHT: 'light',
    DARK: 'dark',
    AUTO: 'auto',
  },
  /** Motion preference: follow the OS, or force animations on/off regardless. */
  MOTION_MODES: {
    AUTO: 'auto',
    REDUCE: 'reduce',
    FULL: 'full',
  },
  ARMBIAN_DETECTION_MODES: {
    DISABLED: 'disabled',
    MODAL: 'modal',
    AUTO: 'auto',
  },
} as const;

/** Must match the platform ids returned by the backend get_system_info */
export const PLATFORM = {
  LINUX: 'linux',
  MACOS: 'macos',
  WINDOWS: 'windows',
} as const;

export const PLATFORM_UA = {
  MACOS: 'Mac',
  WINDOWS: 'Windows',
} as const;

export const PLATFORM_LABEL: Record<string, string> = {
  [PLATFORM.MACOS]: 'macOS',
  [PLATFORM.WINDOWS]: 'Windows',
  [PLATFORM.LINUX]: 'Linux',
};

/** Shared color palette referenced across config modules */
export const PALETTE = {
  RED: '#ef4444',
  GREEN: '#10b981',
  AMBER: '#f59e0b',
  BLUE: '#3b82f6',
  VIOLET: '#8b5cf6',
  CYAN: '#06b6d4',
  SKY: '#0ea5e9',
  SLATE: '#64748b',
  TEAL: '#14b8a6',
  GRAY: '#6b7280',
  ORANGE: '#f2651f',
} as const;

/** UI color constants */
export const COLORS = {
  DEFAULT_ICON: PALETTE.SLATE,
  QR_DARK: '#000000',
  QR_LIGHT: '#ffffff',
  ON_TILE: '#ffffff',
  TERMINAL_FG: '#FFF',
  TERMINAL_BG: '#000',
} as const;

export const QR_CODE = {
  WIDTH: 120,
    MARGIN: 1,
} as const;

/** UI dimension constants */
export const UI = {
  /** Boards row grid in px (GAP twins .boards-row__list); REMOVE_MS mirrors --pager-swap-out in styles/theme.css */
  BOARDS_ROW: { MIN_CARD_WIDTH: 170, GAP: 12, MIN_SLOTS: 2, DEFAULT_SLOTS: 4, REMOVE_MS: 100 },
  /** Joins the parts of a one-line summary (nav sub-lines, profile facts) */
  SUMMARY_SEPARATOR: ' · ',
  /** Joins the values of a profile */
  LIST_SEPARATOR: ', ',
  /** Staggered animation timing for list/grid items */
  STAGGER: {
    MAX_INDEX: 18,
    STEP_S: 0.04,
  },
  /** Modal exit animation duration in milliseconds; mirrors --dur-base */
  MODAL_EXIT_MS: 200,
  /** Toast exit animation duration; mirrors --dur-medium */
  TOAST_EXIT_MS: 300,
  /** Must outlast the last .split.is-entering .side-step delay plus --dur-slow in styles/layout.css */
  ENTRANCE_MS: 1100,
  /** Welcome coverflow: per-distance values are indexed by distance from the focused slide */
  COVERFLOW: {
    FLANK: 2,
    POOL_SIZE: 24,
    SCALE: [1, 0.72, 0.5],
    OPACITY: [1, 0.55, 0.22],
    BLUR_PX: [0, 1.5, 3],
    Z_BASE: 10,
  },
  SKELETON: {
    MIN_VISIBLE_MS: 300,
    MANUFACTURER_PANEL: 12,
    BOARD_PANEL: 10,
    OS_PANEL: 8,
    DEVICE_PANEL: 4,
  },
  MARQUEE: {
    MEASURE_DELAY_MS: 50,
    SEPARATOR_WIDTH: 5,
    SUMMARY_VALUE_WIDTH: 340,
    SUMMARY_TARGET_WIDTH: 300,
  },
  /** Paged card grid fit; COL_MIN and GAP mirror .mfr-grid in styles/layout.css */
  GRID: {
    COL_MIN: 220,
    GAP: 18,
    MIN_ROWS: 1,
    /** Default page cap, sized to avoid loading too many heavy cards (board photos) at once */
    MAX_PER_PAGE: 40,
    INITIAL_PAGE_SIZE: 15,
    /** Logos are light and preloaded, so a high cap fills large monitors without splitting a screenful */
    MANUFACTURER_MAX_PER_PAGE: 120,
    /** Card row (resting height plus gap) for a grid without --grid-card-min/max; mirrors theme.css */
    CARD_ROW: {
      MANUFACTURER: 224,
      BOARD: 268,
    },
  },
  OS_REC_MAX_COLUMNS: 3,
  /** Percent floor that keeps a non-empty storage bar segment visible */
  STORAGE_BAR_MIN_PERCENT: 4,
  /** Icon sizes in pixels */
  ICON_SIZE: {
    SEARCH: 18,
    FLASH_BADGE: 17,
    LOADING: 32,
    EMPTY_STATE: 30,
    EMPTY_STATE_ACTION: 15,
    WIZARD_ITEM: 14,
    WIZARD_TILE: 22,
    /** Mirrored by --button-icon in styles/button.css */
    BUTTON: 16,
    CHEVRON: 14,
    UPDATE_ENTRY: 15,
    ERROR_STEP: 18,
    ERROR_WARNING: 19,
    ERROR_COPY: 15,
    ERROR_CLOSE: 17,
    CACHED_IMAGE: { FACT: 14, GO: 18, CHOSEN: 16 },
    MODAL: 20,
  },
  /** Minimum margin between an anchored popover and the window edge */
  POPOVER_EDGE: 12,
  PROFILE_PICKER: {
    /** Longer lists scroll; the height is in profile-picker.css */
    VISIBLE_ROWS: 3,
  },
  NEW_PROFILE_MENU: {
    WIDTH: 300,
    GAP: 8,
  },
  SELECT_MENU: {
    MIN_WIDTH: 320,
    GAP: 6,
  },
  /** Depth zoom-through page transition; twins of the --settings-* custom properties in theme.css */
  SETTINGS_PAGE: {
    EXIT_MS: 160,
    ENTER_DELAY_MS: 110,
    ENTER_MS: 340,
  },
  /** Share of the hero that must be visible before its entrance plays */
  SETTINGS_HERO: {
    PLAY_THRESHOLD: 0.4,
  },
  /** Profile list grid; CARD_H and GAP mirror .profile-card and .profiles-list in styles/profiles-list.css */
  PROFILES: {
    /** Narrowest card that keeps the square tile and two readable fact columns; two columns from twice this */
    MIN_CARD_WIDTH: 520,
    /** From this card width the four areas sit in labelled columns, wide enough for a fixed address */
    WIDE_CARD_MIN: 900,
    /** Two rows fit under the hero on a 700px window */
    CARD_H: 140,
    GAP: 14,
    MIN_ROWS: 1,
    MAX_PER_PAGE: 24,
    /** Network, user, language and time, access: the facts a card's spec strip lists */
    SPEC_AREAS: 4,
    CAROUSEL_INTERVAL_MS: 2400,
    CAROUSEL_SLIDE_MS: 320,
    /** Share of the square tile a board photo's visible content spans */
    TILE_FILL: 0.84,
  },
  /** Fitting a photo by its opaque pixels (utils/imageFit.ts) */
  IMAGE_FIT: {
    /** Alpha above which a pixel counts as content; drop shadows fade below it */
    ALPHA_MIN: 16,
    /** Upscale cap, so a tiny or nearly empty photo does not blow up */
    MAX_SCALE: 2.4,
    /** Longest side the pixels are sampled at; plenty for a bounding box and cheap for a menu of logos */
    SAMPLE_MAX: 160,
    /** Mean luminance above which a logo's ink counts as light and is darkened for the light plate */
    LIGHT_INK: 0.8,
    /** Ink covering more of its own box than this is an opaque plate, not light lettering */
    PLATE_COVERAGE: 0.9,
    /** Share of ink that already reads on white (dark or saturated) above which a light logo keeps the light plate */
    LIGHT_VISIBLE_MAX: 0.05,
    /** Luminance and chroma that make a pixel read on white */
    VISIBLE_LUM: 0.7,
    VISIBLE_CHROMA: 0.4,
    /** Times its own pixels a photo may be drawn on the writing page, before a large window enlarges the page: a small board must not blur */
    FLASH_MAX_ZOOM: 1.3,
    /** Home board card photo zoom cap; only a photo with wide transparent margins reaches it */
    BOARD_CARD_MAX_ZOOM: 1.3,
    /** Board card photo hover scale and tilt, reserved in its resting zoom; mirror --board-photo-hover-* in styles/theme.css */
    BOARD_CARD_HOVER_SCALE: 1.08,
    BOARD_CARD_HOVER_TILT_DEG: 2,
  },
  /** Editor action bar slide-down; mirrors --action-bar-out in styles/theme.css */
  ACTION_BAR: {
    OUT_MS: 160,
  },
  /** Marks focus moved by code after a mouse action, so base.css hides the keyboard ring there */
  POINTER_FOCUS_ATTR: 'data-pointer-focus',
  PANEL_ERROR_CLASS: 'panel-fail',
  /** The error screen of a flash; its movements are in config/errorMotion.ts */
  ERROR_SCREEN: {
    /** Longest wait for the pieces of a picture: past it the picture shows with what is there */
    DECODE_MAX_MS: 1500,
    /** A hidden page never says that an animation ended: this long after its time it counts as ended */
    END_GRACE_MS: 250,
    /** Longest a pressed Retry waits for the picture */
    SOLVE_MAX_MS: 500,
    /** Two measures of a place closer than this are the same place */
    SAME_PLACE_PX: 0.5,
  },
  /** Choose boards sheet: page sizes, list caps, and timings twinned with styles/theme.css */
  BOARD_SHEET: {
    PER_PAGE: 8,
    REVIEW_PER_PAGE: 6,
    RECENT_BRANDS: 4,
    /** Photos in the footer stack, the last one turning into "+N" when more are picked */
    LEDGER_THUMBS: 4,
    REVIEW_VENDORS: 4,
    PEEK_PHOTOS: 3,
    BRAND_HITS: 5,
    UNDO_MS: 4200,
    /** Share of the photo well a board's visible content spans */
    PHOTO_FILL: 0.72,
    /** Share of a logo tile's inner area a vendor mark covers, so wordmarks and square marks weigh alike */
    LOGO_AREA: 0.5,
    /** Mirrors --brand-menu-close in styles/theme.css */
    MENU_CLOSE_MS: 100,
    SEARCH_KEY: '/',
  },
  /** Page change animation (components/shared/PageSwap.tsx); outlasts --page-swap-dur in case animationend never fires */
  PAGE_SWAP: {
    OUT_FALLBACK_MS: 400,
  },
} as const;

/** Autoconfig limits and timings for the profile forms */
export const AUTOCONFIG = {
  // Wi-Fi limits are in UTF-8 bytes; twin of the Rust autoconfig validator.
  WIFI_NAME_MAX: 32,
  WIFI_KEY_MIN: 8,
  WIFI_KEY_MAX: 63,
  WIFI_PSK_HEX_LENGTH: 64,
  // Twin of config::ssh_keys::URL_MAX_CHARS in Rust (measured in UTF-8 bytes).
  SSH_KEY_URL_MAX_BYTES: 2048,
  SSH_KEY_URL_PREFIX: 'https://',
  /** Longest first user name, checked again by the backend at flash time */
  USER_NAME_MAX: 32,
  KEY_LOOKUP_DEBOUNCE_MS: 600,
} as const;

/** Vendor/manufacturer constants */
export const VENDOR = {
  /** Fallback vendor ID for boards with invalid/missing vendor */
  FALLBACK_ID: 'other',
  FALLBACK_NAME: 'Other',
  /** Vendor shown for a cached image whose board came from its filename only */
  UNKNOWN_NAME: 'Unknown',
} as const;

/** Special board slugs for synthetic selection entries */
export const SLUGS = {
  CUSTOM: 'custom',
  CACHED: 'cached',
  DETECTED: 'detected',
} as const;

/** Image variant identifiers for non-standard image sources */
export const IMAGE_VARIANT = {
  CACHED: 'cached',
  CUSTOM: 'custom',
} as const;

export const LOCAL_SOURCE_LABEL = {
  [IMAGE_VARIANT.CACHED]: 'Cached',
  [IMAGE_VARIANT.CUSTOM]: 'Custom',
} as const;

export const LICENSES = {
  /** Made by scripts/build/licenses before each build, served by the app itself */
  FILE: '/licenses.json',
  /** A shorter line was ended by its author, a longer one was only wrapped */
  WRAPPED_LINE_MIN: 55,
} as const;
