use omnimotion::net::http::{
    constant_time_equal, head_end, normalized_path, parse_head, Head, RequestError, PATH_LIMIT,
};

#[test]
fn a_head_ends_at_the_blank_line() {
    assert_eq!(head_end(b"GET / HTTP/1.1\r\nHost: x\r\n"), None);
    let request = b"GET / HTTP/1.1\r\nHost: x\r\n\r\nbody";
    assert_eq!(head_end(request), Some(request.len() - 4));
}

#[test]
fn heads_give_the_route_length_and_key() {
    let head = parse_head(
        b"POST /weave?x=1 HTTP/1.1\r\ncontent-length: 12\r\nX-API-Key:  secret \r\n\r\n",
    )
    .unwrap();
    assert_eq!(
        head,
        Head {
            method: "POST",
            path: "/weave",
            content_length: Some(12),
            api_key: Some("secret"),
        }
    );
    assert!(head.has_key(b"secret"));
    assert_eq!(head.body_length(), Ok(12));
    let get = parse_head(b"GET /status HTTP/1.0\r\nX-API-Key: wrong\r\n\r\n").unwrap();
    assert!(!get.has_key(b"secret"));
    assert_eq!(get.body_length(), Ok(0));
    let post = parse_head(b"POST /stop HTTP/1.1\r\n\r\n").unwrap();
    assert_eq!(post.api_key, None);
    assert!(!post.has_key(b"secret"));
    assert_eq!(post.body_length(), Err(RequestError::LengthRequired));
}

#[test]
fn an_empty_token_is_matched_by_nothing() {
    let head = parse_head(b"GET /status HTTP/1.1\r\nX-API-Key: \r\n\r\n").unwrap();
    assert!(!head.has_key(b""));
}

#[test]
fn chunked_bodies_need_a_length() {
    assert_eq!(
        parse_head(b"POST /weave HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"),
        Err(RequestError::LengthRequired)
    );
}

#[test]
fn malformed_heads_are_refused() {
    for head in [
        &b"GET /status\r\n\r\n"[..],
        b"GET /status HTTP/2\r\n\r\n",
        b"GET /status HTTP/1.1 extra\r\n\r\n",
        b"GET /../x HTTP/1.1\r\n\r\n",
        b"LONGMETHOD / HTTP/1.1\r\n\r\n",
        b"POST /weave HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\n",
        b"POST /weave HTTP/1.1\r\nContent-Length: x\r\n\r\n",
        b"GET / HTTP/1.1\r\nno colon\r\n\r\n",
        b"GET /\xff HTTP/1.1\r\n\r\n",
    ] {
        assert_eq!(parse_head(head), Err(RequestError::Malformed), "{head:?}");
    }
    let long = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(PATH_LIMIT));
    assert_eq!(parse_head(long.as_bytes()), Err(RequestError::Malformed));
}

#[test]
fn paths_are_canonical() {
    assert_eq!(normalized_path("/?cache=1"), Some("/"));
    assert_eq!(normalized_path("/script.js"), Some("/script.js"));
    assert_eq!(normalized_path("/../secret"), None);
    assert_eq!(normalized_path("/%2e%2e/secret"), None);
    assert_eq!(normalized_path("//script.js"), None);
}

#[test]
fn authentication_compares_content_and_length() {
    assert!(constant_time_equal(b"secret", b"secret"));
    assert!(!constant_time_equal(b"secret", b"secrex"));
    assert!(!constant_time_equal(b"secret", b"secret-long"));
}
