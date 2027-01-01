// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;

/// A server on this computer that takes one request and answers with these bytes. Join it once the answer is read.
pub fn answer_once(answer: impl AsRef<[u8]> + Send + 'static) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]);
        // A client that has read enough hangs up.
        let _ = stream.write_all(answer.as_ref());
    });
    (url, server)
}

/// Nothing listens there.
pub fn silent_address() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}/file", listener.local_addr().unwrap())
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}
