use super::*;

#[test]
fn split_path_query_returns_path_and_query_components() {
    let (path, query) = split_path_query("/select?table=users&limit=10");
    assert_eq!(path, "/select");
    assert_eq!(query, "table=users&limit=10");
}

#[test]
fn split_path_query_with_no_query_returns_empty_string() {
    let (path, query) = split_path_query("/health");
    assert_eq!(path, "/health");
    assert!(query.is_empty());
}

#[test]
fn response_into_http_emits_well_formed_payload() {
    let response = Response::text("ok");
    let http = String::from_utf8(response.into_http()).expect("valid utf-8");

    assert!(http.starts_with("HTTP/1.1 200 OK"));
    assert!(http.contains("Content-Length: 2"));
    assert!(http.ends_with("\r\n\r\nok"));
}

#[test]
fn format_payload_preview_handles_empty_and_long_inputs() {
    assert_eq!(format_payload_preview(""), "(empty)");

    let short = "hello world";
    assert_eq!(format_payload_preview(short), short);

    let long = "a".repeat(250);
    let preview = format_payload_preview(&long);
    assert!(
        preview.starts_with(&"a".repeat(200)),
        "preview should start with truncated content"
    );
    assert!(preview.ends_with(" [truncated 250 bytes]"));
}

#[test]
fn method_not_allowed_returns_405_status() {
    let response = Response::method_not_allowed();
    let http = String::from_utf8(response.into_http()).expect("valid utf-8");
    assert!(http.starts_with("HTTP/1.1 405 METHOD NOT ALLOWED"));
    assert!(http.contains("Method not allowed"));
}

#[test]
fn has_path_detects_registered_route() {
    let mut app = WebApp::new();
    app.add_route("GET", "/select", |_| Response::text("ok"));

    assert!(app.has_path("/select"));
    assert!(!app.has_path("/missing"));
}

#[test]
fn content_length_from_headers_reads_value() {
    let headers = "\
GET /insert HTTP/1.1\r
Host: localhost\r
Content-Length: 42\r
User-Agent: test\r
\r
";
    assert_eq!(content_length_from_headers(headers), 42);
}

#[test]
fn find_header_end_detects_separator() {
    let request = b"POST /insert HTTP/1.1\r\nHost: x\r\n\r\n{}";
    let idx = find_header_end(request).expect("terminator");
    assert_eq!(idx, "POST /insert HTTP/1.1\r\nHost: x\r\n\r\n".len());
}

