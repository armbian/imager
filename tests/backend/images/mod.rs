// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use super::*;
use crate::utils::test_server::{answer_once, client, silent_address};

async fn answered_with(answer: &'static str) -> Result<Vec<u32>, AppError> {
    let (url, server) = answer_once(answer);
    let result = ask(&url).await;
    server.join().unwrap();
    result
}

async fn ask(url: &str) -> Result<Vec<u32>, AppError> {
    let answer: ApiResponse<Vec<u32>> = ask_api(client().get(url), "boards").await?;
    Ok(answer.data)
}

#[tokio::test]
async fn an_answer_that_is_no_use_is_a_fault_of_the_server() {
    for answer in [
        "HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\n\r\n",
        "HTTP/1.1 404 Not Found\r\nconnection: close\r\n\r\n{\"data\":[]}",
        "HTTP/1.1 502 Bad Gateway\r\ncontent-type: text/html\r\nconnection: close\r\n\r\n<html></html>",
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{\"boards\":[]}",
    ] {
        let error = answered_with(answer).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::CatalogServerError, "{error}");
    }
    let good = "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{\"data\":[1,2],\"meta\":{}}";
    assert_eq!(answered_with(good).await, Ok(vec![1, 2]));
}

#[tokio::test]
async fn a_missing_or_cut_answer_is_about_the_connection() {
    let silent = answered_with("").await.unwrap_err();
    let cut = answered_with("HTTP/1.1 200 OK\r\ncontent-length: 900\r\n\r\n{\"data\":[1")
        .await
        .unwrap_err();
    let refused = ask(&silent_address()).await.unwrap_err();
    let sign_in_page = answered_with(
        "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\nconnection: close\r\n\r\n<html></html>",
    )
    .await
    .unwrap_err();
    for error in [silent, cut, refused, sign_in_page] {
        assert_eq!(error.code(), ErrorCode::CatalogUnavailable, "{error}");
    }
}

#[tokio::test]
async fn the_error_of_the_api_is_told_only_without_a_usable_saved_copy() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("api-boards.json");
    for code in [ErrorCode::CatalogServerError, ErrorCode::CatalogUnavailable] {
        let error = AppError::new(code, "why");
        let missing: Result<Vec<u32>, _> = saved_copy_or(&copy, error.clone()).await;
        assert_eq!(missing, Err(error));
    }

    let error = AppError::new(ErrorCode::CatalogServerError, "why");
    std::fs::write(&copy, "[1,2]").unwrap();
    assert_eq!(saved_copy_or(&copy, error.clone()).await, Ok(vec![1, 2]));

    std::fs::write(&copy, "[1,").unwrap();
    let damaged: Result<Vec<u32>, _> = saved_copy_or(&copy, error.clone()).await;
    assert_eq!(damaged, Err(error));
}
