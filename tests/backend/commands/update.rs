// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::test_server::{answer_once, client};

fn reply(assets: &str) -> GitHubRelease {
    let text = format!(
        r#"{{"tag_name":"v2.6.0","name":"2.6.0","body":null,"html_url":"","published_at":""{assets}}}"#
    );
    serde_json::from_str::<ReleaseReply>(&text).unwrap().into()
}

fn picture(body: &[u8]) -> Vec<u8> {
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
    [head.as_bytes(), body].concat()
}

#[test]
fn a_release_has_a_cover_only_with_a_file_of_that_name() {
    assert!(reply(r#","assets":[{"name":"latest.json"},{"name":"cover.png"}]"#).has_cover);
    assert!(!reply(r#","assets":[{"name":"my-cover.png"}]"#).has_cover);
    assert!(!reply("").has_cover);
}

#[test]
fn only_a_version_becomes_part_of_an_address() {
    assert_eq!(release_tag(" 2.6.0 ").unwrap(), "v2.6.0");
    assert_eq!(release_tag("v2.6.0-rc.1").unwrap(), "v2.6.0-rc.1");
    for refused in ["", "v", "../../other", "2.6.0/x", "2.6.0?x", "2.6.0#x"] {
        assert!(release_tag(refused).is_err(), "{refused}");
    }
}

#[tokio::test]
async fn the_cover_comes_as_a_data_uri() {
    let (url, server) = answer_once(picture(PNG_SIGNATURE));
    let cover = cover_at(&client(), &url).await.unwrap();
    server.join().unwrap();
    assert_eq!(cover, "data:image/png;base64,iVBORw0KGgo=");
}

#[tokio::test]
async fn a_cover_that_is_no_picture_or_too_large_is_refused() {
    let large = [PNG_SIGNATURE, &vec![0; releases::COVER_MAX_BYTES]].concat();
    for body in [b"<html>".to_vec(), large] {
        let (url, server) = answer_once(picture(&body));
        let refused = cover_at(&client(), &url).await.unwrap_err();
        server.join().unwrap();
        assert_eq!(refused.code(), ErrorCode::ReleaseNotesUnavailable);
    }
}
