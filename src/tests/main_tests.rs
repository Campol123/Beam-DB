use super::*;
use crate::api::{Request, Response};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn fake_request(body: &str) -> Request {
    Request {
        method: "POST".into(),
        path: "/insert".into(),
        query: String::new(),
        body: body.into(),
    }
}

fn response_body(resp: Response) -> String {
    let http = String::from_utf8(resp.into_http()).expect("valid http response");
    http.split("\r\n\r\n").nth(1).unwrap_or("").to_string()
}

struct TableGuard {
    name: String,
}

impl TableGuard {
    fn new(prefix: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time went backwards")
            .as_nanos();
        Self {
            name: format!("{prefix}_{unique}"),
        }
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn path(&self) -> std::path::PathBuf {
        Path::new("data").join(format!("{}.parquet", self.name))
    }
}

impl Drop for TableGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path());
    }
}

#[test]
fn data_payload_single_becomes_single_element_vec() {
    let mut map = Map::new();
    map.insert("name".into(), Value::String("Alice".into()));
    let payload = DataPayload::Single(map.clone());
    assert_eq!(payload.into_vec(), vec![map]);
}

#[test]
fn data_payload_multiple_becomes_vec_with_all_entries() {
    let mut first = Map::new();
    first.insert("id".into(), json!(1));
    let mut second = Map::new();
    second.insert("id".into(), json!(2));
    let payload = DataPayload::Multiple(vec![first.clone(), second.clone()]);
    assert_eq!(payload.into_vec(), vec![first, second]);
}

#[test]
fn value_to_string_covers_common_variants() {
    assert_eq!(value_to_string(json!("hello")), "hello");
    assert_eq!(value_to_string(json!(123)), "123");
    assert_eq!(value_to_string(json!(true)), "true");
    assert_eq!(value_to_string(Value::Null), "null");
    assert_eq!(value_to_string(json!(["a", 1])), r#"["a",1]"#);
}

#[test]
fn parse_table_param_extracts_and_decodes_table_name() {
    let query = "foo=1&table=users%2F2024&bar=baz";
    assert_eq!(
        parse_table_param(query),
        Some("users/2024".to_string())
    );
}

#[test]
fn parse_table_param_returns_none_without_table() {
    assert_eq!(parse_table_param("foo=1&bar=2"), None);
}

#[test]
fn percent_decode_returns_original_for_invalid_utf8() {
    assert_eq!(percent_decode("%C3"), "%C3");
}

#[test]
fn insert_record_rejects_invalid_json() {
    let request = fake_request("not json");
    let response = insert_record(&request);
    assert!(response_body(response).starts_with("Invalid JSON payload"));
}

#[test]
fn insert_record_requires_non_empty_payload() {
    let request = fake_request(r#"{"table_name":"users","data":[]}"#);
    let response = insert_record(&request);
    assert_eq!(response_body(response), "No records found in payload");
}

#[test]
fn insert_and_select_round_trip_records() {
    let table = TableGuard::new("api_roundtrip");

    let payload = json!({
        "table_name": table.name(),
        "data": [
            { "name": "Alice", "age": 30 },
            { "name": "Bob", "city": "Paris" }
        ]
    });

    let insert_req = fake_request(&payload.to_string());
    let insert_resp = insert_record(&insert_req);
    let insert_body = response_body(insert_resp);
    assert!(
        insert_body.starts_with("Received insert"),
        "insert response: {insert_body}"
    );

    let select_req = Request {
        method: "GET".into(),
        path: "/select".into(),
        query: format!("table={}", table.name()),
        body: String::new(),
    };
    let select_resp = select_all(&select_req);
    let body = response_body(select_resp);

    type Row = BTreeMap<String, String>;
    let rows: Vec<Row> = serde_json::from_str(&body).expect("valid json rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        BTreeMap::from([
            ("age".into(), "30".into()),
            ("name".into(), "Alice".into())
        ])
    );
    assert_eq!(
        rows[1],
        BTreeMap::from([
            ("city".into(), "Paris".into()),
            ("name".into(), "Bob".into())
        ])
    );
}

