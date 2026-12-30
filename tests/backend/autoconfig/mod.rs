// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::test_scratch_dir;

/// The two blocking steps of a prep with the keys already in hand.
fn prepare_tracked(
    source: &Path,
    temp_dir: &Path,
    profile: &ResolvedProfile,
    require_marker: bool,
    state: &FlashState,
) -> Result<WorkingCopy, PrepError> {
    check_source(source, require_marker, &profile.config, state)?;
    copy_and_inject(source, temp_dir, profile, require_marker, state)
}

fn empty() -> AutoconfigConfig {
    AutoconfigConfig {
        apply_network: None,
        ethernet_enabled: None,
        wifi_enabled: None,
        wifi_ssid: None,
        wifi_key: None,
        wifi_country_code: None,
        use_static_ip: None,
        static_ip: None,
        static_mask: None,
        static_gateway: None,
        static_dns: None,
        locale: None,
        timezone: None,
        lang_based_on_location: None,
        root_password: None,
        root_key_url: None,
        user_name: None,
        user_password: None,
        user_key_url: None,
        user_shell: None,
        user_real_name: None,
        remote_config_url: None,
    }
}

fn host() -> HostRegion {
    HostRegion {
        locale: "it_IT.UTF-8".to_string(),
        timezone: s("Europe/Rome"),
    }
}

fn render(c: &AutoconfigConfig) -> String {
    render_preset(c, false, &host()).unwrap()
}

fn s(v: &str) -> Option<String> {
    Some(v.to_string())
}

/// Everything a non-empty preset carries after the profile's own keys, with no user and no region set.
const DEFAULTS_TAIL: &str = "PRESET_USER_SHELL=\"bash\"\nPRESET_CONNECT_WIRELESS=\"n\"\n";
const DEFAULT_REGION: &str = "PRESET_LOCALE=\"en_US.UTF-8\"\nSET_LANG_BASED_ON_LOCATION=\"y\"\n";

#[test]
fn empty_config_renders_nothing() {
    assert_eq!(render(&empty()), "");
    let mut blank = empty();
    blank.locale = Some(String::new());
    blank.root_key_url = s("  ");
    blank.user_name = s(" ");
    blank.apply_network = Some(false);
    assert_eq!(
        render(&blank),
        "",
        "presetIsEmpty twin: blanks count as unset"
    );
}

#[test]
fn every_field_presetisempty_counts_makes_the_preset_non_empty() {
    type Set = fn(&mut AutoconfigConfig);
    let setters: [(&str, Set); 12] = [
        ("applyNetwork", |c| c.apply_network = Some(true)),
        ("locale", |c| c.locale = s("de_DE.UTF-8")),
        ("timezone", |c| c.timezone = s("Europe/Berlin")),
        ("langBasedOnLocation", |c| {
            c.lang_based_on_location = Some(false)
        }),
        ("rootPassword", |c| c.root_password = s(" ")),
        ("rootKeyUrl", |c| {
            c.root_key_url = s("https://github.com/a.keys")
        }),
        ("userName", |c| c.user_name = s("pi")),
        ("userPassword", |c| c.user_password = s("pw")),
        ("userKeyUrl", |c| {
            c.user_key_url = s("https://github.com/a.keys")
        }),
        ("userShell", |c| c.user_shell = Some(UserShell::Zsh)),
        ("userRealName", |c| c.user_real_name = s("Pi")),
        ("remoteConfigUrl", |c| {
            c.remote_config_url = s("https://e.com/c")
        }),
    ];
    for (field, set) in setters {
        let mut c = empty();
        set(&mut c);
        let out = render(&c);
        assert!(
            out.ends_with("PRESET_CONNECT_WIRELESS=\"n\"\n"),
            "{field}: {out}"
        );
    }
}

#[test]
fn a_network_only_preset_gets_shell_and_region_defaults() {
    let mut c = empty();
    c.apply_network = Some(true);
    c.ethernet_enabled = Some(true);
    assert_eq!(
        render(&c),
        format!(
            "PRESET_NET_CHANGE_DEFAULTS=\"1\"\nPRESET_NET_ETHERNET_ENABLED=\"1\"\n{DEFAULT_REGION}{DEFAULTS_TAIL}"
        )
    );
}

#[test]
fn network_keys_gated_on_apply_network() {
    let mut c = empty();
    c.wifi_ssid = s("home");
    assert!(!render(&c).contains("PRESET_NET_WIFI_SSID"));

    c.apply_network = Some(true);
    c.wifi_enabled = Some(true);
    c.wifi_key = s("password");
    let out = render(&c);
    assert!(out.contains("PRESET_NET_CHANGE_DEFAULTS=\"1\"\n"));
    assert!(out.contains("PRESET_NET_WIFI_SSID=\"home\"\n"));
}

#[test]
fn an_open_wifi_network_closes_the_line_the_board_leaves_empty() {
    for key in [None, s("")] {
        let mut c = empty();
        c.apply_network = Some(true);
        c.wifi_enabled = Some(true);
        c.wifi_ssid = s("Cafe Open");
        c.wifi_key = key;

        let preset = render(&c);

        assert!(
            preset.contains("PRESET_NET_WIFI_SSID=\"Cafe Open\\\": {} #\"\n"),
            "{preset}"
        );
        assert!(!preset.contains("PRESET_NET_WIFI_KEY"), "{preset}");
    }
}

#[test]
fn dns_becomes_a_plain_address_list() {
    for (typed, written) in [
        ("8.8.8.8, 1.1.1.1", Some("8.8.8.8,1.1.1.1")),
        ("8.8.8.8,1.1.1.1", Some("8.8.8.8,1.1.1.1")),
        (" 8.8.8.8  1.1.1.1 ", Some("8.8.8.8,1.1.1.1")),
        ("8.8.8.8,,;1.1.1.1", Some("8.8.8.8")),
        (
            "2001:4860:4860::8888, 9.9.9.9",
            Some("2001:4860:4860::8888,9.9.9.9"),
        ),
        ("dns.google, 1.1.1.1, 300.1.1.1", Some("1.1.1.1")),
        ("junk, more junk", None),
        ("", None),
    ] {
        assert_eq!(normalize_dns(typed).as_deref(), written, "{typed:?}");
    }
    let mut c = empty();
    c.apply_network = Some(true);
    c.use_static_ip = Some(true);
    c.static_dns = s("nope");
    assert!(!render(&c).contains("PRESET_NET_STATIC_DNS"));
    c.static_dns = s("8.8.8.8, 1.1.1.1");
    assert!(render(&c).contains("PRESET_NET_STATIC_DNS=\"8.8.8.8,1.1.1.1\"\n"));
}

#[test]
fn user_names_are_lowercased_or_refused() {
    let named = |n: &str| {
        let mut c = empty();
        c.user_name = s(n);
        preset_user_name(&c)
    };
    assert_eq!(named(" John ").unwrap().as_deref(), Some("john"));
    for (typed, written) in [
        ("pi4", "pi4"),
        ("Jean-Luc", "jean-luc"),
        ("john_doe", "john_doe"),
        ("a-_", "a-_"),
    ] {
        assert_eq!(named(typed).unwrap().as_deref(), Some(written));
    }
    assert_eq!(named(&"a".repeat(32)).unwrap().map(|n| n.len()), Some(32));
    assert_eq!(named("   ").unwrap(), None);
    for bad in [
        "john.doe",
        "John Smith",
        "4you",
        "_john",
        "-john",
        "jöhn",
        &"a".repeat(33),
    ] {
        let err = named(bad).unwrap_err();
        assert!(err.starts_with(TAG_USER_NAME_INVALID), "{bad}: {err}");
        assert!(!err.contains(bad), "the error never echoes the name");
    }
    let mut c = empty();
    c.user_name = s("John Smith");
    assert!(render_preset(&c, false, &host()).is_err());
}

#[test]
fn a_user_gets_a_default_real_name_and_root_gets_the_user_password() {
    let mut c = empty();
    c.user_name = s("JOHN");
    c.user_password = s(" user pw ");
    let out = render(&c);
    assert!(out.contains("PRESET_USER_NAME=\"john\"\n"), "{out}");
    assert!(out.contains("PRESET_DEFAULT_REALNAME=\"John\"\n"), "{out}");
    assert!(
        out.contains("PRESET_ROOT_PASSWORD=\" user pw \"\n"),
        "{out}"
    );
    assert!(out.contains("PRESET_USER_SHELL=\"bash\"\n"), "{out}");

    c.root_password = s("root pw");
    c.user_real_name = s(" Jo:hn\u{7} Smith ");
    let out = render(&c);
    assert!(out.contains("PRESET_ROOT_PASSWORD=\"root pw\"\n"), "{out}");
    assert!(
        out.contains("PRESET_DEFAULT_REALNAME=\"John Smith\"\n"),
        "{out}"
    );

    c.user_real_name = s(" : ");
    assert!(render(&c).contains("PRESET_DEFAULT_REALNAME=\"John\"\n"));

    c.user_name = s("jean-luc");
    assert!(render(&c).contains("PRESET_DEFAULT_REALNAME=\"Jean-luc\"\n"));
}

#[test]
fn no_user_means_no_real_name_and_no_borrowed_root_password() {
    let mut c = empty();
    c.user_password = s("pw");
    c.user_real_name = s("Someone");
    let out = render(&c);
    assert!(!out.contains("PRESET_ROOT_PASSWORD"), "{out}");
    assert!(!out.contains("PRESET_DEFAULT_REALNAME"), "{out}");
}

#[test]
fn fetched_keys_are_files_in_the_image_and_never_links() {
    let mut c = with_keys("pi");
    c.root_password = s("pw");
    for user in [s("pi"), None] {
        c.user_name = user;
        let keys = || Some(KEY_LINE.to_string());
        let profile = ResolvedProfile::new(c.clone(), keys(), keys(), host()).unwrap();
        let out = profile.render().unwrap();
        assert!(!out.contains("PRESET_ROOT_KEY"), "{out}");
        assert!(!out.contains("https:"), "{out}");
        assert!(
            out.contains("PRESET_USER_KEY=\"file:///root/.imager-user-authorized-keys\"\n"),
            "{out}"
        );
        let written: Vec<_> = image_entries(&profile, &out)
            .iter()
            .map(|e| e.path)
            .map(str::to_string)
            .collect();
        assert_eq!(
            written,
            [
                "/root/.ssh",
                "/root/.ssh/authorized_keys",
                "/root/.imager-user-authorized-keys",
                "/root/.not_logged_in_yet"
            ]
        );
    }
    assert!(!render(&c).contains("_KEY="));
}

#[test]
fn region_comes_from_the_host_only_when_asked() {
    let mut c = empty();
    c.lang_based_on_location = Some(true);
    assert!(render(&c).starts_with(
        "PRESET_LOCALE=\"it_IT.UTF-8\"\nPRESET_TIMEZONE=\"Europe/Rome\"\nSET_LANG_BASED_ON_LOCATION=\"n\"\n"
    ));
    c.lang_based_on_location = Some(false);
    assert!(render(&c).starts_with(DEFAULT_REGION));
    c.lang_based_on_location = None;
    c.root_password = s("pw");
    assert!(render(&c).starts_with(DEFAULT_REGION));

    let mut typed = empty();
    typed.lang_based_on_location = Some(true);
    typed.locale = s(" de_DE.UTF-8 ");
    let out = render(&typed);
    assert!(out.starts_with(
        "PRESET_LOCALE=\"de_DE.UTF-8\"\nPRESET_TIMEZONE=\"Europe/Rome\"\nSET_LANG_BASED_ON_LOCATION=\"n\"\n"
    ), "{out}");
}

#[test]
fn only_a_locale_or_only_a_time_zone_is_a_whole_profile() {
    let mut locale = empty();
    locale.locale = s("de_DE.UTF-8");
    assert_eq!(
        render(&locale),
        format!("PRESET_LOCALE=\"de_DE.UTF-8\"\nSET_LANG_BASED_ON_LOCATION=\"y\"\n{DEFAULTS_TAIL}")
    );
    let mut zone = empty();
    zone.timezone = s("Asia/Tokyo");
    assert_eq!(
        render(&zone),
        format!("PRESET_LOCALE=\"en_US.UTF-8\"\nPRESET_TIMEZONE=\"Asia/Tokyo\"\nSET_LANG_BASED_ON_LOCATION=\"n\"\n{DEFAULTS_TAIL}")
    );
}

#[test]
fn an_unreadable_host_zone_is_left_to_the_board() {
    let mut c = empty();
    c.lang_based_on_location = Some(true);
    let host = HostRegion::from_raw(Some("it-IT"), None);
    let out = render_preset(&c, false, &host).unwrap();
    assert!(
        out.starts_with("PRESET_LOCALE=\"it_IT.UTF-8\"\nSET_LANG_BASED_ON_LOCATION=\"y\"\n"),
        "{out}"
    );
    assert!(!out.contains("PRESET_TIMEZONE"), "{out}");
}

#[test]
fn host_values_are_validated_or_defaulted() {
    for (raw, locale) in [
        ("it-IT", "it_IT.UTF-8"),
        ("en_US.UTF-8", "en_US.UTF-8"),
        ("de_DE.UTF-8@euro", "de_DE.UTF-8"),
        ("zh-Hans-CN", "zh_CN.UTF-8"),
        ("fil-PH", "fil_PH"),
        ("hi-IN", "hi_IN"),
        ("en-IT", "en_US.UTF-8"),
        ("de-US", "de_DE.UTF-8"),
        ("pt-AO", "pt_PT.UTF-8"),
        ("sv-US", "sv_SE.UTF-8"),
        ("es-419", "es_ES.UTF-8"),
        ("fr", "fr_FR.UTF-8"),
        ("tlh-US", "en_US.UTF-8"),
        ("C", "en_US.UTF-8"),
        ("", "en_US.UTF-8"),
        ("x\"$(reboot)-IT", "en_US.UTF-8"),
    ] {
        assert_eq!(
            HostRegion::from_raw(Some(raw), None).locale,
            locale,
            "{raw}"
        );
    }
    for (raw, zone) in [
        ("Europe/Rome", Some("Europe/Rome")),
        (
            "America/Argentina/Buenos_Aires",
            Some("America/Argentina/Buenos_Aires"),
        ),
        ("Etc/GMT+5", Some("Etc/GMT+5")),
        ("W. Europe Standard Time", None),
        ("../etc/passwd", None),
        ("Europe//Rome", None),
        ("", None),
    ] {
        assert_eq!(
            HostRegion::from_raw(None, Some(raw)).timezone.as_deref(),
            zone,
            "{raw}"
        );
    }
    let here = HostRegion::detect();
    assert!(glibc_locales().any(|name| name == here.locale));
    assert!(here.timezone.is_none_or(|zone| is_valid_timezone(&zone)));
}

#[test]
fn chosen_locales_are_written_as_locale_gen_lists_them() {
    let mut c = empty();
    for (typed, written) in [
        ("de_DE.UTF-8", "de_DE.UTF-8"),
        ("hi_IN.UTF-8", "hi_IN"),
        ("sr_RS@latin", "sr_RS@latin"),
        ("sr_RS.UTF-8@latin", "sr_RS@latin"),
        ("ca_ES@valencia", "ca_ES@valencia"),
        ("C.UTF-8", "C.UTF-8"),
        ("zz_ZZ.UTF-8", "zz_ZZ.UTF-8"),
    ] {
        c.locale = s(typed);
        assert!(
            render(&c).starts_with(&format!("PRESET_LOCALE=\"{written}\"\n")),
            "{typed}"
        );
    }
}

#[test]
fn shell_special_chars_escaped() {
    let mut c = empty();
    c.user_password = s("a\"b$c`d\\e");
    assert!(render(&c).contains("PRESET_USER_PASSWORD=\"a\\\"b\\$c\\`d\\\\e\"\n"));
}

#[test]
fn a_chosen_shell_wins_over_the_default() {
    let mut c = empty();
    c.user_shell = Some(UserShell::Zsh);
    assert!(render(&c).contains("PRESET_USER_SHELL=\"zsh\"\n"));
}

fn padded() -> AutoconfigConfig {
    let mut c = empty();
    c.apply_network = Some(true);
    c.wifi_enabled = Some(true);
    c.wifi_ssid = s(" My Net ");
    c.wifi_key = s("k e \"y\" ! ");
    c.wifi_country_code = s(" IT ");
    c.use_static_ip = Some(true);
    c.static_ip = s("192.168.1.50 ");
    c.static_mask = s(" 255.255.255.0");
    c.static_gateway = s(" 192.168.1.1 ");
    c.static_dns = s(" 8.8.8.8, 1.1.1.1 ");
    c.locale = s(" en_US.UTF-8 ");
    c.timezone = s("Europe/Rome ");
    c.root_password = s(" root pw ");
    c.root_key_url = s(" https://github.com/r.keys ");
    c.user_name = s(" armbian ");
    c.user_password = s(" user pw ");
    c.user_key_url = s("https://github.com/u.keys ");
    c.user_shell = Some(UserShell::Bash);
    c.user_real_name = s(" Armbian User ");
    c
}

const PADDED_PRESET: &str = "PRESET_NET_CHANGE_DEFAULTS=\"1\"\n\
    PRESET_NET_WIFI_ENABLED=\"1\"\n\
    PRESET_NET_WIFI_SSID=\" My Net \"\n\
    PRESET_NET_WIFI_KEY=\"k e \\\"y\\\" ! \"\n\
    PRESET_NET_WIFI_COUNTRYCODE=\"IT\"\n\
    PRESET_NET_USE_STATIC=\"1\"\n\
    PRESET_NET_STATIC_IP=\"192.168.1.50\"\n\
    PRESET_NET_STATIC_MASK=\"255.255.255.0\"\n\
    PRESET_NET_STATIC_GATEWAY=\"192.168.1.1\"\n\
    PRESET_NET_STATIC_DNS=\"8.8.8.8,1.1.1.1\"\n\
    PRESET_LOCALE=\"en_US.UTF-8\"\n\
    PRESET_TIMEZONE=\"Europe/Rome\"\n\
    SET_LANG_BASED_ON_LOCATION=\"n\"\n\
    PRESET_ROOT_PASSWORD=\" root pw \"\n\
    PRESET_USER_NAME=\"armbian\"\n\
    PRESET_USER_PASSWORD=\" user pw \"\n\
    PRESET_USER_KEY=\"file:///root/.imager-user-authorized-keys\"\n\
    PRESET_USER_SHELL=\"bash\"\n\
    PRESET_DEFAULT_REALNAME=\"Armbian User\"\n\
    PRESET_CONNECT_WIRELESS=\"n\"\n";

#[test]
fn structural_values_are_trimmed_and_secrets_kept_verbatim() {
    assert_eq!(
        render_preset(&padded(), true, &host()).unwrap(),
        PADDED_PRESET
    );
}

#[test]
fn a_blank_structural_value_is_skipped_or_defaulted() {
    let mut c = padded();
    c.static_ip = s("   ");
    c.timezone = s(" ");
    let out = render(&c);
    assert!(!out.contains("PRESET_NET_STATIC_IP="), "{out}");
    assert!(!out.contains("PRESET_TIMEZONE"), "{out}");
    assert!(out.ends_with("PRESET_CONNECT_WIRELESS=\"n\"\n"), "{out}");
}

#[test]
fn user_names_already_in_the_image_are_refused() {
    let files = |path: &str| -> Result<Vec<u8>, WriteConfError> {
        Ok(match path {
            cfg::PASSWD_PATH => {
                b"root:x:0:0:root:/root:/bin/bash\nsshd:x:100:65534::/run/sshd:/usr/sbin/nologin\n"
                    .to_vec()
            }
            _ => b"root:x:0:\nnetdev:x:106:\n".to_vec(),
        })
    };
    assert!(check_accounts(Some("john"), true, files).is_ok());
    for taken in ["root", "sshd", "netdev"] {
        let err = check_accounts(Some(taken), true, files).unwrap_err();
        assert!(err.starts_with(TAG_USER_NAME_TAKEN), "{taken}: {err}");
    }
    let unreadable = |_: &str| -> Result<Vec<u8>, WriteConfError> {
        Err(WriteConfError::Ext4("missing".into()))
    };
    let err = check_accounts(Some("john"), true, unreadable).unwrap_err();
    assert!(err.starts_with(TAG_USERS_UNREADABLE), "{err}");
}

#[test]
fn account_databases_must_be_well_formed_before_firstlogin_reuse_can_be_excluded() {
    let check = |passwd: &str, group: &str| {
        check_accounts(Some("newuser"), true, |path| {
            Ok(if path == cfg::PASSWD_PATH {
                passwd
            } else {
                group
            }
            .as_bytes()
            .to_vec())
        })
    };
    for row in [
        "daemon:x:999:999::/var/lib/daemon:/usr/sbin/nologin\n",
        NOBODY_PASSWD,
        "_apt:x:100:65534::/nonexistent:/usr/sbin/nologin\n",
        "nixbld:x:60001:60001::/var/empty:/usr/sbin/nologin\n",
        "User:x:65534:65534::/nonexistent:/usr/sbin/nologin\n",
    ] {
        assert!(check(&format!("{ROOT_PASSWD}{row}"), ROOT_GROUP).is_ok());
    }
    for row in [
        "other:x:1000:1000::/home/other:/bin/bash\n",
        "last:x:60000:60000::/home/last:/bin/bash\n",
        "nobody:x:1000:1000::/nonexistent:/usr/sbin/nologin\n",
    ] {
        let err = check(&format!("{ROOT_PASSWD}{row}"), ROOT_GROUP).unwrap_err();
        assert!(err.starts_with(TAG_EXISTING_USER), "{err}");
    }
    for row in [
        "broken",
        "broken:x:abc:1000::/tmp:/bin/sh",
        "broken:x:+1000:1000::/tmp:/bin/sh",
        "broken:x:4294967296:1000::/tmp:/bin/sh",
        "broken:x:0:bad::/tmp:/bin/sh",
        "broken:x:0:0::/tmp",
        "bad name:x:0:0::/tmp:/bin/sh",
        "root:x:0:0::/tmp:/bin/sh",
    ] {
        let err = check(&format!("{ROOT_PASSWD}{row}"), ROOT_GROUP).unwrap_err();
        assert!(err.starts_with(TAG_USERS_UNREADABLE), "{row}: {err}");
    }
    for group in [
        "",
        "root:x:bad:\n",
        "root:x:0:bad member\n",
        "root:x:0:a,,b\n",
    ] {
        assert!(check(ROOT_PASSWD, group)
            .unwrap_err()
            .starts_with(TAG_USERS_UNREADABLE));
    }
}

#[test]
fn wifi_key_lengths_are_utf8_bytes_and_only_active_wifi_is_validated() {
    let mut profile = empty();
    profile.apply_network = Some(true);
    profile.wifi_enabled = Some(true);
    for valid in [
        "",
        "éééé",
        "😀😀",
        "12345678",
        "1234\"5678",
        "12345678 ",
        &"x".repeat(63),
        &"aF".repeat(32),
    ] {
        profile.wifi_key = s(valid);
        assert!(validate_profile(&profile).is_ok(), "{} bytes", valid.len());
    }
    for invalid in [
        "ééé",
        "1234567",
        "1234\\5678",
        " 12345678",
        "\t12345678",
        &"é".repeat(32),
        &"g".repeat(64),
        &"a".repeat(65),
    ] {
        profile.wifi_key = s(invalid);
        assert!(validate_profile(&profile)
            .unwrap_err()
            .starts_with(TAG_WIFI_KEY_INVALID));
    }
    profile.wifi_key = None;
    for (ssid, ok) in [
        (" My Net's ", true),
        ("My \"Net\"", false),
        ("My\\Net", false),
        ("0123456789abcdef0123456789abcdef", true),
        ("0123456789abcdef0123456789abcdefg", false),
        ("éééééééééééééééé", true),
        ("ééééééééééééééééé", false),
    ] {
        profile.wifi_ssid = s(ssid);
        match render_preset(&profile, false, &host()) {
            Ok(_) => assert!(ok, "{ssid}"),
            Err(e) => assert!(
                !ok && e.starts_with("[AUTOCONFIG_WIFI_SSID_INVALID] "),
                "{e}"
            ),
        }
    }
    profile.wifi_enabled = Some(false);
    assert!(validate_profile(&profile).is_ok());
    profile.wifi_enabled = Some(true);
    profile.apply_network = None;
    assert!(validate_profile(&profile).is_ok());
}

#[test]
fn locale_syntax_is_not_an_availability_check() {
    let mut profile = empty();
    for locale in [
        "C.UTF-8",
        " zz_ZZ.UTF-8 ",
        "fil_PH.UTF-8",
        "de.UTF-8",
        "sr_RS@latin",
        "uz_UZ.UTF-8@cyrillic",
    ] {
        profile.locale = s(locale);
        assert!(render_preset(&profile, false, &host()).is_ok(), "{locale}");
    }
    for locale in [
        "C",
        "EN_us.UTF8",
        "de_DE@euro",
        "de_DE.UTF-8@euro",
        "sr_RS@",
        "sr_RS@Latin",
        "sr@latin",
        "sr_RS@latin.UTF-8",
        "en-US.UTF-8",
        "éé_US.UTF-8",
        "a_ZZ.UTF-8",
    ] {
        profile.locale = s(locale);
        assert!(validate_profile(&profile)
            .unwrap_err()
            .starts_with(TAG_LOCALE_INVALID));
    }
}

#[test]
fn a_remote_configuration_may_come_with_local_accounts() {
    let mut c = with_keys("imager");
    c.user_password = s("pw");
    c.remote_config_url = s(" http://example.test/setup ");
    let out = render(&c);
    assert!(out.contains("PRESET_USER_NAME=\"imager\"\n"), "{out}");
    assert!(out.contains("PRESET_ROOT_PASSWORD=\"pw\"\n"), "{out}");
    assert!(
        out.contains("PRESET_CONFIGURATION=\"http://example.test/setup\"\n"),
        "{out}"
    );
}

#[test]
fn the_resolved_profile_debug_hides_keys_and_secrets() {
    let mut c = empty();
    c.user_name = s("pi");
    c.root_password = s("SECRET-ROOT");
    let profile = ResolvedProfile::new(
        c,
        Some("ssh-ed25519 SECRETKEY".into()),
        Some("ssh-ed25519 SECRETUSER".into()),
        host(),
    )
    .unwrap();
    let shown = format!("{profile:?}");
    assert!(!shown.contains("SECRET"), "{shown}");
    assert!(shown.contains("root_keys_set: true"), "{shown}");
}

#[tokio::test]
async fn a_key_download_that_fails_refuses_the_flash() {
    // Nothing listens there once the listener is gone.
    let gone = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = Some(format!("https://{gone}/keys"));
    let mut root = empty();
    root.root_password = s("pw");
    root.root_key_url = url.clone();
    let mut user = empty();
    user.user_name = s("pi");
    user.user_password = s("pw");
    user.user_key_url = url;
    let mut typed_user = user.clone();
    typed_user.user_name = None;
    for config in [root, user, typed_user] {
        match resolve_profile(config, Arc::new(FlashState::new())).await {
            Err(PrepError::Failed(e)) => {
                assert!(e.starts_with("[SSH_KEYS_NETWORK] "), "{e}")
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn a_cancel_stops_a_key_download_that_hangs() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut c = empty();
    c.root_password = s("pw");
    c.root_key_url = Some(format!("https://{}/keys", listener.local_addr().unwrap()));
    let state = Arc::new(FlashState::new());
    let running = tokio::spawn(resolve_profile(c, state.clone()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(state.prep_stage(), Some("fetching_keys"));

    let started = Instant::now();
    state.cancel();
    assert_eq!(running.await.unwrap().err(), Some(PrepError::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(state.prep_stage(), None);
}

// Lines copied from armbian-firstlogin of 26.11 and of 26.08.
pub(crate) const NEW_FIRSTLOGIN: &str = r#"#!/bin/bash
			YAML+="          password: |-\n"
	uid_max=$(awk '$1 == "UID_MAX" {print $2}' /etc/login.defs 2> /dev/null)
		if ! grep '^[a-zA-Z][a-zA-Z0-9_-]*$' <<< "$username" > /dev/null; then
"#;
const OLD_FIRSTLOGIN: &str = r#"#!/bin/bash
		if [[ -n "${PRESET_NET_WIFI_KEY}" ]]; then         YAML+="          password: \"$PRESET_NET_WIFI_KEY\"\n" ; fi
	existing_user=$(awk -F: '$3 >= 1000 && $1 != "nobody" {print $1; exit}' /etc/passwd)
		if ! grep '^[a-zA-Z][a-zA-Z0-9]*$' <<< "$username" > /dev/null; then
"#;

#[tokio::test]
async fn an_older_script_in_the_image_gets_its_own_rules() {
    let dir = tempfile::tempdir().unwrap();
    let named = |name: &str| {
        let mut c = empty();
        c.user_name = s(name);
        c
    };
    let mut quoted = empty();
    quoted.apply_network = Some(true);
    quoted.wifi_enabled = Some(true);
    quoted.wifi_key = s("1234\"5678");
    let mut wifi_off = quoted.clone();
    wifi_off.wifi_enabled = Some(false);
    let nix = format!("{ROOT_PASSWD}{NOBODY_PASSWD}nix:x:60001:60001::/x:/bin/sh\n");
    let clean = format!("{ROOT_PASSWD}{NOBODY_PASSWD}");

    for (config, passwd, on_old) in [
        (
            named("jean-luc"),
            &clean,
            "[AUTOCONFIG_USER_NAME_OLD_IMAGE] ",
        ),
        (
            named("john_doe"),
            &clean,
            "[AUTOCONFIG_USER_NAME_OLD_IMAGE] ",
        ),
        (quoted, &clean, "[AUTOCONFIG_WIFI_KEY_OLD_IMAGE] "),
        (named("john"), &nix, "[AUTOCONFIG_EXISTING_USER] "),
        (named("john"), &clean, FAKE_RESOLVER_CALLED),
        (wifi_off, &clean, FAKE_RESOLVER_CALLED),
    ] {
        for (script, expected) in [
            (NEW_FIRSTLOGIN, FAKE_RESOLVER_CALLED),
            (OLD_FIRSTLOGIN, on_old),
        ] {
            let Some(rootfs) = fixture_rootfs(dir.path(), passwd, ROOT_GROUP, Some(script)) else {
                return;
            };
            let (disk, _) = disk_around(dir.path(), &rootfs, "disk.img");
            let raw = prep_error(&disk, &dir.path().join("work"), config.clone()).await;
            assert!(raw.starts_with(expected), "{raw}");
            match preflight_bare_profile(&rootfs, &config) {
                Ok(()) => assert_eq!(expected, FAKE_RESOLVER_CALLED),
                Err(e) => assert!(e.starts_with(expected), "{e}"),
            }
        }
    }
}

#[test]
fn an_unreadable_script_gets_the_older_rules() {
    let mut c = empty();
    c.user_name = s("jean-luc");
    let missing = |_: &str| Err(WriteConfError::Ext4("missing".into()));
    let err = check_image(&c, Some("jean-luc"), missing).unwrap_err();
    assert!(err.starts_with(TAG_USER_NAME_OLD_IMAGE), "{err}");
}

#[test]
fn a_full_disk_has_its_own_tag() {
    let full = || std::io::Error::from(std::io::ErrorKind::StorageFull);
    for failure in [
        io_failed("copy", full()),
        injection_error(WriteConfError::Io(full())),
    ] {
        assert!(failure.starts_with("[AUTOCONFIG_NO_SPACE] "), "{failure}");
    }
}

const KEY_LINE: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIDgv2rp6WIB7aAlusRYNNcc8UkSS4fZFJbEjajT7nI/n t\n";

fn e2fs_tool(name: &str) -> Option<PathBuf> {
    [
        "/opt/homebrew/opt/e2fsprogs/sbin/",
        "/usr/local/opt/e2fsprogs/sbin/",
        "/sbin/",
        "/usr/sbin/",
    ]
    .iter()
    .map(|dir| PathBuf::from(format!("{dir}{name}")))
    .find(|p| p.exists())
}

/// A bare mkfs.ext4 rootfs with /root, the first-login marker and an /etc/passwd holding `taken`; None without e2fsprogs.
const ROOT_PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\n";
const ROOT_GROUP: &str = "root:x:0:\n";
const NOBODY_PASSWD: &str = "nobody:x:65534:65534::/nonexistent:/usr/sbin/nologin\n";
const KEYS_URL: &str = "https://example.test/keys";

fn armbian_like_rootfs(dir: &Path, taken: &str) -> Option<PathBuf> {
    let passwd = format!("{ROOT_PASSWD}{taken}:x:1000:1000::/home/{taken}:/bin/bash\n");
    fixture_rootfs(dir, &passwd, ROOT_GROUP, Some(NEW_FIRSTLOGIN))
}

pub(crate) fn fixture_rootfs(
    dir: &Path,
    passwd: &str,
    group: &str,
    firstlogin: Option<&str>,
) -> Option<PathBuf> {
    let (mkfs, debugfs) = (e2fs_tool("mkfs.ext4")?, e2fs_tool("debugfs")?);
    let image = dir.join("rootfs.img");
    std::fs::File::create(&image)
        .unwrap()
        .set_len(64 << 20)
        .unwrap();
    assert!(std::process::Command::new(mkfs)
        .args(["-q", "-F", "-b", "4096"])
        .arg(&image)
        .status()
        .unwrap()
        .success());
    let passwd_file = dir.join("passwd");
    let group_file = dir.join("group");
    std::fs::write(&passwd_file, passwd).unwrap();
    std::fs::write(&group_file, group).unwrap();
    let marker = dir.join("marker");
    std::fs::write(&marker, firstlogin.unwrap_or_default()).unwrap();
    let script = dir.join("setup.debugfs");
    std::fs::write(
        &script,
        format!(
            "mkdir root\nsif root mode 040700\nmkdir etc\nwrite {p} etc/passwd\nwrite {g} etc/group\n\
             mkdir usr\nmkdir usr/lib\nmkdir usr/lib/armbian\n{m}",
            p = passwd_file.display(),
            g = group_file.display(),
            m = if firstlogin.is_some() {
                format!("write {} usr/lib/armbian/armbian-firstlogin\n", marker.display())
            } else {
                String::new()
            }
        ),
    )
    .unwrap();
    assert!(std::process::Command::new(debugfs)
        .arg("-w")
        .arg("-f")
        .arg(&script)
        .arg(&image)
        .output()
        .unwrap()
        .status
        .success());
    Some(image)
}

fn debugfs_stat(image: &Path, path: &str) -> String {
    let out = std::process::Command::new(e2fs_tool("debugfs").unwrap())
        .arg("-R")
        .arg(format!("stat {path}"))
        .arg(image)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn keys_and_preset_land_root_only_in_a_bare_rootfs() {
    let dir = tempfile::tempdir().unwrap();
    let passwd = format!("{ROOT_PASSWD}{NOBODY_PASSWD}");
    let Some(image) = fixture_rootfs(dir.path(), &passwd, ROOT_GROUP, Some(NEW_FIRSTLOGIN)) else {
        return;
    };
    let mut c = empty();
    c.user_name = s("pi");
    c.user_password = s("pw");
    c.root_key_url = s("https://github.com/r.keys");
    c.user_key_url = s("https://github.com/u.keys");
    let profile =
        ResolvedProfile::new(c, Some(KEY_LINE.into()), Some(KEY_LINE.into()), host()).unwrap();

    preflight_bare_profile(&image, &profile.config).unwrap();
    inject_into_bare_ext4_image(&image, &profile).unwrap();

    for (path, mode) in [
        (cfg::ROOT_SSH_DIR, "0700"),
        (cfg::ROOT_AUTHORIZED_KEYS, "0600"),
        (cfg::USER_KEYS_FILE, "0600"),
        (cfg::PRESET_PATH, "0600"),
    ] {
        let stat = debugfs_stat(&image, path);
        assert!(stat.contains(&format!("Mode:  {mode}")), "{path}: {stat}");
        assert!(
            stat.contains("User:     0   Group:     0"),
            "{path}: {stat}"
        );
    }
    let fsck = std::process::Command::new(e2fs_tool("e2fsck").unwrap())
        .arg("-fn")
        .arg(&image)
        .output()
        .unwrap();
    assert!(
        fsck.status.success(),
        "{}",
        String::from_utf8_lossy(&fsck.stdout)
    );
}

/// An MBR disk around `rootfs`, as a cached image looks, written to `name` in `dir`.
fn disk_around(dir: &Path, rootfs: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    let mut disk = vec![0u8; 1 << 20];
    disk[0x1be + 4] = 0x83;
    disk[0x1be + 8..0x1be + 12].copy_from_slice(&2048u32.to_le_bytes());
    disk[0x1be + 12..0x1be + 16].copy_from_slice(&((64u32 << 20) / 512).to_le_bytes());
    disk[510] = 0x55;
    disk[511] = 0xaa;
    disk.extend_from_slice(&std::fs::read(rootfs).unwrap());
    let path = dir.join(name);
    std::fs::write(&path, &disk).unwrap();
    (path, disk)
}

fn with_keys(user: &str) -> AutoconfigConfig {
    let mut config = empty();
    config.user_name = s(user);
    config.root_key_url = s(KEYS_URL);
    config.user_key_url = s(KEYS_URL);
    config
}

const FAKE_RESOLVER_CALLED: &str = "fake resolver called";

async fn prep_error(source: &Path, temp_dir: &Path, config: AutoconfigConfig) -> String {
    let state = Arc::new(FlashState::new());
    let result = prepare_steps(
        source.into(),
        temp_dir.into(),
        config,
        true,
        state.clone(),
        |_, _| async { Err(PrepError::Failed(FAKE_RESOLVER_CALLED.into())) },
    )
    .await;
    assert_eq!(state.prep_stage(), None);
    match result {
        Err(PrepError::Failed(e)) => e,
        other => panic!("expected a refusal, got {:?}", other.map(|_| ())),
    }
}

#[tokio::test]
async fn block_and_ufs_source_refusals_come_before_any_key_request() {
    let dir = tempfile::tempdir().unwrap();
    let Some(rootfs) = armbian_like_rootfs(dir.path(), "pi") else {
        return;
    };
    let (source, disk) = disk_around(dir.path(), &rootfs, "disk.img");
    let temp_dir = dir.path().join("work");

    let taken = prep_error(&source, &temp_dir, with_keys("PI")).await;
    assert!(taken.starts_with(TAG_USER_NAME_TAKEN), "{taken}");
    let existing = prep_error(&source, &temp_dir, with_keys("john")).await;
    assert!(existing.starts_with(TAG_EXISTING_USER), "{existing}");

    for (passwd, group, marker, expected) in [
        (ROOT_PASSWD, ROOT_GROUP, None, TAG_NOT_ARMBIAN),
        (
            ROOT_PASSWD,
            "broken group row",
            Some(NEW_FIRSTLOGIN),
            TAG_USERS_UNREADABLE,
        ),
        (
            ROOT_PASSWD,
            ROOT_GROUP,
            Some(NEW_FIRSTLOGIN),
            FAKE_RESOLVER_CALLED,
        ),
    ] {
        let rootfs = fixture_rootfs(dir.path(), passwd, group, marker).unwrap();
        let (path, _) = disk_around(dir.path(), &rootfs, "other.img");
        let error = prep_error(&path, &temp_dir, with_keys("john")).await;
        assert!(error.starts_with(expected), "{error}");
    }
    assert!(!temp_dir.exists(), "no working copy at any step");
    assert!(std::fs::read(&source).unwrap() == disk, "source untouched");
}

#[tokio::test]
async fn account_preflight_is_repeated_on_the_private_copy() {
    let dir = tempfile::tempdir().unwrap();
    let Some(rootfs) = fixture_rootfs(dir.path(), ROOT_PASSWD, ROOT_GROUP, Some(NEW_FIRSTLOGIN))
    else {
        return;
    };
    let (source, _) = disk_around(dir.path(), &rootfs, "source.img");
    let occupied = armbian_like_rootfs(dir.path(), "pi").unwrap();
    let (replacement, _) = disk_around(dir.path(), &occupied, "replacement.img");
    let work = dir.path().join("work");
    let result = prepare_steps(
        source.clone(),
        work.clone(),
        with_keys("john"),
        true,
        Arc::new(FlashState::new()),
        |config, _| async {
            std::fs::copy(&replacement, &source).unwrap();
            ResolvedProfile::new(config, Some(KEY_LINE.into()), Some(KEY_LINE.into()), host())
                .map_err(PrepError::Failed)
        },
    )
    .await;
    assert!(matches!(result, Err(PrepError::Failed(ref e)) if e.starts_with(TAG_EXISTING_USER)));
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
    assert!(std::fs::read(&source).unwrap() == std::fs::read(&replacement).unwrap());
}

#[tokio::test]
#[ignore = "requires ARMBIAN_TEST_IMAGE and a new ARMBIAN_TEST_OUTPUT path for an offline QEMU run"]
async fn prepare_opt_in_qemu_fixture() {
    let source =
        PathBuf::from(std::env::var_os("ARMBIAN_TEST_IMAGE").expect("set ARMBIAN_TEST_IMAGE"));
    let output =
        PathBuf::from(std::env::var_os("ARMBIAN_TEST_OUTPUT").expect("set ARMBIAN_TEST_OUTPUT"));
    assert!(
        source
            .symlink_metadata()
            .expect("input must exist")
            .is_file(),
        "input must be a plain regular file"
    );
    let temp = tempfile::tempdir().unwrap();
    let mut config = empty();
    config.user_name = s("imagerproof");
    config.user_password = s("imager-fixture-only");
    config.root_password = config.user_password.clone();
    config.locale = s("C.UTF-8");
    config.timezone = s("Etc/UTC");
    let copy = prepare_flash_copy(
        source,
        temp.path().join("prep"),
        config,
        true,
        Arc::new(FlashState::new()),
    )
    .await
    .expect("production profile preparation failed");
    let preset = read_rootfs_file_capped(copy.path(), cfg::PRESET_PATH, 4096).unwrap();
    let preset = std::str::from_utf8(&preset).unwrap();
    assert!(preset.contains("PRESET_USER_NAME=\"imagerproof\"\n"));
    assert!(preset.contains("PRESET_LOCALE=\"C.UTF-8\"\n"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(cfg::FILE_MODE);
    }
    let mut output = options
        .open(output)
        .expect("output must be a new regular file");
    let mut input = std::fs::File::open(copy.path()).unwrap();
    std::io::copy(&mut input, &mut output).expect("write QEMU fixture");
    output.sync_all().expect("flush QEMU fixture");
}

#[test]
fn working_copy_never_touches_the_source() {
    let dir = test_scratch_dir("wc-test");
    let temp_dir = dir.join("work");
    let source = dir.join("source.img");
    let original = vec![0x5au8; 64 * 1024];
    std::fs::write(&source, &original).unwrap();

    let result = prepare_tracked(&source, &temp_dir, &resolved(), false, &FlashState::new());

    match result {
        Err(PrepError::Failed(e)) => assert!(e.starts_with("[AUTOCONFIG_FAILED] "), "{e}"),
        _ => panic!("a non-ext4 image must be refused"),
    }
    assert_eq!(std::fs::read(&source).unwrap(), original);
    assert!(!temp_dir.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

fn resolved() -> ResolvedProfile {
    ResolvedProfile::new(profile(), None, None, host()).unwrap()
}

fn profile() -> AutoconfigConfig {
    let mut config = empty();
    config.locale = Some("en_US.UTF-8".to_string());
    config
}

#[test]
fn a_cancel_before_prep_makes_no_copy() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, b"image").unwrap();
    let temp_dir = dir.path().join("work");
    let state = FlashState::new();
    state
        .is_cancelled
        .store(true, std::sync::atomic::Ordering::SeqCst);

    let result = prepare_tracked(&source, &temp_dir, &resolved(), false, &state);

    assert_eq!(result.err(), Some(PrepError::Cancelled));
    assert!(!temp_dir.exists());
    assert_eq!(state.prep_stage(), None);
}

#[tokio::test]
async fn a_rejected_raw_layout_never_resolves_keys_or_opens_a_working_copy() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, vec![0x5au8; 64 * 1024]).unwrap();
    let temp_dir = dir.path().join("work");
    let state = Arc::new(FlashState::new());

    let result = prepare_steps(
        source,
        temp_dir.clone(),
        with_keys("pi"),
        false,
        state.clone(),
        |_, _| async { panic!("invalid raw layout must not resolve keys") },
    )
    .await;

    assert!(matches!(result, Err(PrepError::Failed(_))));
    assert_eq!(state.prep_stage(), None);
    assert!(!temp_dir.exists());
}

#[cfg(unix)]
#[test]
fn working_copy_is_owner_only_before_the_preset_lands() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, b"image").unwrap();
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o644)).unwrap();
    let temp_dir = dir.path().join("work");

    let copy = create_private_copy(&source, &temp_dir).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(copy.path()), config::autoconfig::FILE_MODE);
    assert_eq!(mode(&temp_dir), config::autoconfig::DIR_MODE);
    assert_eq!(mode(&source), 0o644, "the source keeps its own mode");
    drop(copy);
    assert_eq!(std::fs::read_dir(&temp_dir).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn a_linked_temp_dir_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.img");
    std::fs::write(&source, b"image").unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let link = dir.path().join("work");
    std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
    let linked = create_private_copy(&source, &link).err().unwrap();
    assert!(linked.starts_with("[AUTOCONFIG_FAILED] "), "{linked}");
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn the_startup_sweep_removes_only_stale_copies_in_its_dir() {
    let dir = tempfile::tempdir().unwrap();
    let temp_dir = dir.path().join("work");
    std::fs::create_dir_all(temp_dir.join("nested")).unwrap();
    let ours = temp_dir.join(format!("{}.1.img", std::process::id()));
    let junk = temp_dir.join("leftover.img");
    let fresh = temp_dir.join("fresh.img");
    let nested = temp_dir.join("nested").join("1.1.img");
    let outside = dir.path().join("1.1.img");
    for path in [&ours, &junk, &fresh, &nested, &outside] {
        std::fs::write(path, b"PRESET_USER_PASSWORD=x").unwrap();
    }
    crate::utils::test_files::set_modified(&junk, std::time::SystemTime::UNIX_EPOCH);
    #[cfg(unix)]
    let dead = {
        let dead = temp_dir.join(format!("{}.1.img", i32::MAX));
        std::fs::write(&dead, b"x").unwrap();
        dead
    };

    let removed = sweep_stale_working_copies(&temp_dir);
    assert!(ours.exists(), "a copy of this process is in use");
    assert!(!junk.exists());
    assert!(fresh.exists(), "no owner pid and still recent");
    assert!(
        nested.exists() && outside.exists(),
        "nothing outside the dir itself"
    );
    #[cfg(unix)]
    {
        assert!(!dead.exists(), "the process that made it is gone");
        assert_eq!(removed, 2);
    }
    #[cfg(not(unix))]
    assert_eq!(removed, 1);
}

#[test]
fn a_custom_image_is_checked_before_any_copy() {
    let dir = test_scratch_dir("wc-marker");
    let temp_dir = dir.join("work");
    let source = dir.join("custom.img");
    let original = vec![0x5au8; 64 * 1024];
    std::fs::write(&source, &original).unwrap();
    let mut config = empty();
    config.root_password = Some("secret".to_string());
    let profile = ResolvedProfile::new(config, None, None, host()).unwrap();

    let err = match prepare_tracked(&source, &temp_dir, &profile, true, &FlashState::new()) {
        Err(PrepError::Failed(e)) => e,
        other => panic!("expected a refusal, got {:?}", other.map(|_| ())),
    };

    assert!(err.contains("ext4"), "{err}");
    assert!(!temp_dir.exists(), "the refusal comes before the copy");
    assert_eq!(std::fs::read(&source).unwrap(), original);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An MBR disk with an ext4 boot partition and a larger LUKS rootfs; None without e2fsprogs.
fn luks_disk(dir: &Path) -> Option<PathBuf> {
    const BOOT_BYTES: u64 = 64 << 20;
    const ROOT_BYTES: u64 = 65 << 20;
    let mkfs = e2fs_tool("mkfs.ext4")?;
    let boot = dir.join("boot.img");
    std::fs::File::create(&boot)
        .unwrap()
        .set_len(BOOT_BYTES)
        .unwrap();
    assert!(std::process::Command::new(mkfs)
        .args(["-q", "-F", "-b", "4096"])
        .arg(&boot)
        .status()
        .unwrap()
        .success());
    let (path, mut disk) = disk_around(dir, &boot, "luks.img");
    let root_sector = (disk.len() / 512) as u32;
    disk[0x1ce + 4] = 0x83;
    disk[0x1ce + 8..0x1ce + 12].copy_from_slice(&root_sector.to_le_bytes());
    disk[0x1ce + 12..0x1ce + 16].copy_from_slice(&((ROOT_BYTES / 512) as u32).to_le_bytes());
    disk.extend_from_slice(b"LUKS\xba\xbe");
    disk.resize((u64::from(root_sector) * 512 + ROOT_BYTES) as usize, 0);
    std::fs::write(&path, disk).unwrap();
    Some(path)
}

#[test]
fn an_image_that_ignores_a_boot_preset_is_refused_before_the_copy() {
    let dir = tempfile::tempdir().unwrap();
    let Some(source) = luks_disk(dir.path()) else {
        return;
    };
    let temp_dir = dir.path().join("work");
    let profile = ResolvedProfile::new(with_keys("pi"), None, None, host()).unwrap();
    let result = prepare_tracked(&source, &temp_dir, &profile, true, &FlashState::new());
    let Err(PrepError::Failed(refused)) = result else {
        panic!("expected a refusal");
    };
    assert!(refused.starts_with("[AUTOCONFIG_FAILED] "), "{refused}");
    assert!(!temp_dir.exists());
}

#[test]
fn a_luks_image_gets_the_preset_and_the_keys_on_its_boot_partition() {
    let dir = tempfile::tempdir().unwrap();
    let Some(source) = luks_disk(dir.path()) else {
        return;
    };
    write_file_into_boot_partition(&source, cfg::BOOT_PRESET_SUPPORTED, b"1\n", 0o644).unwrap();
    let before = std::fs::read(&source).unwrap();
    let keys = || Some(KEY_LINE.to_string());
    let profile = ResolvedProfile::new(with_keys("pi"), keys(), keys(), host()).unwrap();

    let copy = prepare_tracked(
        &source,
        &dir.path().join("work"),
        &profile,
        true,
        &FlashState::new(),
    )
    .unwrap();

    let boot = dir.path().join("written.img");
    std::fs::write(
        &boot,
        &std::fs::read(copy.path()).unwrap()[1 << 20..65 << 20],
    )
    .unwrap();
    let preset = read_bare_ext4_file_capped(&boot, "/armbian-preset.conf", 4096).unwrap();
    let preset = String::from_utf8(preset).unwrap();
    assert!(preset.contains("PRESET_USER_NAME=\"pi\"\n"), "{preset}");
    assert!(!preset.contains(KEYS_URL), "{preset}");
    assert!(preset.contains(cfg::ROOT_AUTHORIZED_KEYS), "{preset}");
    assert!(
        std::fs::read(&source).unwrap() == before,
        "source untouched"
    );
}

#[test]
#[cfg(unix)]
fn sourcing_the_boot_preset_writes_the_exact_keys_root_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let keys = "ssh-ed25519 AAAA== it's \"me\" $HOME `id` \\ !x %s\nssh-rsa BBBB= two\n";
    let some = || Some(keys.to_string());
    let profile = ResolvedProfile::new(with_keys("pi"), some(), some(), host()).unwrap();
    let preset = profile.render_for_boot_partition().unwrap();
    assert!(preset.contains("PRESET_USER_KEY=\"file:///root/.imager-user-authorized-keys\"\n"));
    let script = dir.path().join("preset");
    let here = format!(" {}/", dir.path().display());
    std::fs::write(&script, preset.replace(" /root/", &here)).unwrap();
    for _ in 0..2 {
        let run = std::process::Command::new("bash")
            .args(["-c", ". \"$1\"", "_"])
            .arg(&script)
            .output()
            .unwrap();
        assert!(run.status.success() && run.stderr.is_empty(), "{run:?}");
    }
    for file in [".ssh/authorized_keys", ".imager-user-authorized-keys"] {
        let path = dir.path().join(file);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), keys);
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    let ssh = dir.path().join(".ssh").metadata().unwrap();
    assert_eq!(ssh.permissions().mode() & 0o777, 0o700);
}

#[test]
fn boot_marker_verdicts_refuse_old_images_and_read_errors() {
    assert!(boot_marker_verdict(Ok(true)).is_ok());
    for probe in [
        Ok(false),
        Err(WriteConfError::NoBootPartition("x".into())),
        Err(WriteConfError::Io(std::io::Error::other("boom"))),
    ] {
        let refused = boot_marker_verdict(probe).unwrap_err();
        assert!(refused.starts_with("[AUTOCONFIG_FAILED] "), "{refused}");
    }
}

#[test]
fn a_directory_is_never_probed_as_an_image() {
    let dir = test_scratch_dir("wc-marker-dir");
    assert!(matches!(
        has_firstlogin_marker(&dir),
        Err(WriteConfError::UnsupportedImage(_))
    ));
    assert!(find_destination(&dir.join("missing.img")).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn marker_verdicts_keep_missing_apart_from_read_errors() {
    assert!(marker_verdict(Ok(true)).is_ok());
    let missing = marker_verdict(Ok(false)).unwrap_err();
    assert!(missing.starts_with(TAG_NOT_ARMBIAN), "{missing}");
    let no_ext4 = marker_verdict(Err(WriteConfError::NoExt4Rootfs("x".into()))).unwrap_err();
    assert!(no_ext4.starts_with("[AUTOCONFIG_FAILED] "), "{no_ext4}");
    let io = marker_verdict(Err(WriteConfError::Io(std::io::Error::other("boom")))).unwrap_err();
    assert!(io.starts_with("[AUTOCONFIG_FAILED] "), "{io}");
    assert!(io.contains("Failed to read"), "{io}");
}

#[tokio::test]
async fn every_other_preparation_failure_carries_the_general_tag() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file");
    std::fs::write(&file, b"x").unwrap();
    let missing = dir.path().join("missing.img");
    let work = dir.path().join("work");
    for failure in [
        create_private_copy(&missing, &work).err().unwrap(),
        create_private_copy(&file, &file.join("work"))
            .err()
            .unwrap(),
        injection_error(WriteConfError::Ext4("boom".into())),
        injection_error(WriteConfError::ValidationFailed("boom".into())),
        blocking::<()>(|| panic!("boom"))
            .await
            .unwrap_err()
            .into_flash_error(),
        prep_error(&missing, &work, empty()).await,
    ] {
        assert!(failure.starts_with("[AUTOCONFIG_FAILED] "), "{failure}");
    }
}

#[test]
fn debug_output_never_shows_secrets() {
    let mut config = empty();
    config.wifi_key = Some("SECRET-WIFI".to_string());
    config.root_password = Some("SECRET-ROOT".to_string());
    config.user_password = Some("SECRET-USER".to_string());
    config.root_key_url = Some("https://SECRET/keys".to_string());
    config.remote_config_url = Some("https://SECRET/conf".to_string());
    config.user_name = Some("SECRET-NAME".to_string());
    let shown = format!("{config:?}");
    assert!(!shown.contains("SECRET"), "{shown}");
    assert!(shown.contains("wifi_key_set: true"));
}
