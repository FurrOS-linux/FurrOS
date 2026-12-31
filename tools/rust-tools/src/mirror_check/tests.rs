use super::{
    images::{sample, State},
    packages::Check,
    Endpoint,
};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

#[test]
fn curl_status_accepts_lf_and_crlf_without_relaxing_header_checks() {
    for ending in ["\n", "\r\n"] {
        let out = format!("206{ending}{{\"etag\":[\"test\"]}}{ending}");
        let (status, headers) = super::parse_write_out(out.as_bytes()).unwrap();
        assert_eq!(status, 206);
        assert_eq!(headers["etag"][0], "test");
    }
    for invalid in [
        "200",
        " 200\n{}",
        "+200\n{}",
        "20\n{}",
        "200\r\r\n{}",
        "200\r\n[]",
        "200\r\n{\"etag\":[],\"etag\":[]}",
    ] {
        assert!(super::parse_write_out(invalid.as_bytes()).is_err());
    }
}

#[test]
fn refuse_a_local_tool_error_before_publishing_mirror_status() {
    for version in [
        "curl 7.88.1",
        "curl 8.3.0",
        "curl invalid",
        "something 10.1.0",
    ] {
        assert!(super::check_curl(&format!("{version}\nProtocols: http https"), "https").is_err());
    }
    for version in ["8.4.0", "8.12.1", "9.0.0"] {
        let output = format!("curl {version} (x86_64)\nProtocols: http https\n");
        assert!(super::check_curl(&output, "https").is_ok());
    }
    let local = "curl 8.4.0\nProtocols: http file\n";
    assert!(super::check_curl(local, "http").is_ok());
    assert!(super::check_curl(local, "https").is_err());
}

fn once(code: u16, headers: &str, bytes: Vec<u8>) -> (Endpoint, thread::JoinHandle<String>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = Endpoint::local(socket.local_addr().unwrap().port()).unwrap();
    let msg = format!("HTTP/1.1 {code} Fixture\r\nConnection: close\r\n{headers}\r\n");
    let worker = thread::spawn(move || {
        socket.set_nonblocking(true).unwrap();
        let limit = Instant::now() + Duration::from_secs(8);
        let mut client = loop {
            match socket.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < limit => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("{e}"),
            }
        };
        client.set_nonblocking(false).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut req = vec![];
        let mut tmp = [0u8; 1024];
        while !req.ends_with(b"\r\n\r\n") {
            let n = client.read(&mut tmp).unwrap();
            assert!(n > 0 && req.len() < 8192);
            req.extend_from_slice(&tmp[..n]);
        }
        client.write_all(msg.as_bytes()).unwrap();
        let _ = client.write_all(&bytes);
        String::from_utf8(req).unwrap().to_lowercase()
    });
    (endpoint, worker)
}

#[test]
fn three_ranges_must_match_size_digest_and_offset() {
    assert!(Endpoint::local(0).is_err());
    assert!(Endpoint::project("localhost").is_err());
    let bytes = vec![b'x'; 4096];
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let good = "Content-Range: bytes 50000-54095/100000\r\n";
    for (status, headers, body, expected) in [
        (206, good, bytes.clone(), State::Ok),
        (206, good, vec![b'y'; 4096], State::Mismatch),
        (206, good, vec![b'x'; 4095], State::Bad),
        (206, good, vec![b'x'; 4097], State::Bad),
        (
            206,
            "Content-Range: bytes 50000-54095/100001\r\n",
            bytes.clone(),
            State::Bad,
        ),
        (
            206,
            "Content-Range: bytes 50000-54095/100000\r\nContent-Encoding: gzip\r\n",
            bytes.clone(),
            State::Bad,
        ),
        (200, "Content-Length: 100000\r\n", vec![], State::Full),
        (200, "Content-Length: 100001\r\n", vec![], State::Bad),
        (302, "Location: /other.iso\r\n", vec![], State::Bad),
    ] {
        let (endpoint, worker) = once(status, headers, body);
        let value = sample(&endpoint, "/image.iso", 100000, 50000, &hash).unwrap_or(State::Bad);
        let req = worker.join().unwrap();
        assert_eq!(value, expected, "{status} {headers}");
        assert!(
            req.contains("range: bytes=50000-54095\r\n")
                && req.contains("accept-encoding: identity")
        );
    }
}
#[test]
fn mutable_index_needs_fresh_bytes_even_with_a_newer_local_timestamp() {
    let bytes = b"reviewed index".to_vec();
    let sha = format!("{:x}", Sha256::digest(&bytes));
    for (status, headers, conditional, body, error) in [
        (200, "", false, bytes.clone(), ""),
        (200, "", true, bytes.clone(), ""),
        (
            200,
            "Last-Modified: Wed, 30 Dec 2026 10:00:00 GMT\r\n",
            true,
            bytes.clone(),
            "Last-Modified",
        ),
        (304, "", true, vec![], "304"),
        (404, "", false, vec![], "404"),
        (200, "", true, vec![1, 2], "SHA-256"),
        (
            200,
            "Content-Encoding: gzip\r\n",
            true,
            bytes.clone(),
            "encoding",
        ),
        (
            200,
            "Content-Length: 36000000\r\n",
            false,
            vec![],
            "too large",
        ),
    ] {
        let (endpoint, server) = once(status, headers, body);
        let result = Check {
            path: "/furros.db".into(),
            sha: sha.clone(),
            conditional,
        }
        .verify(&endpoint);
        let req = server.join().unwrap();
        assert_eq!(req.contains("if-modified-since: "), conditional);
        if conditional {
            let date = req
                .lines()
                .find_map(|line| line.strip_prefix("if-modified-since: "))
                .unwrap();
            assert!(date.ends_with(" gmt"), "{date}");
            chrono::DateTime::parse_from_rfc2822(&date.to_ascii_uppercase()).unwrap();
        }
        if error.is_empty() {
            result.unwrap()
        } else {
            let e = result.unwrap_err().to_string();
            assert!(e.contains(error), "{e}")
        }
    }
}
