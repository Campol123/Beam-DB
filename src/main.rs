mod api;
mod db;

use api::{Request, Response};
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

fn main() -> std::io::Result<()> {
    let mut app = api::create();

    // Register routes by pairing a path with a handler function.
    api::post(&mut app, "/insert", insert_record);
    api::get(&mut app, "/select", select_all);

    api::run(app, "127.0.0.1:8080")
}

fn insert_record(req: &Request) -> Response {
    match serde_json::from_str::<InsertPayload>(&req.body) {
        Ok(payload) => {
            let records = payload.data.into_vec();

            if records.is_empty() {
                return Response::text("No records found in payload");
            }

            let normalized_records = records
                .into_iter()
                .map(|record| {
                    record
                        .into_iter()
                        .map(|(k, v)| (k, value_to_string(v)))
                        .collect::<BTreeMap<_, _>>()
                })
                .collect::<Vec<_>>();

            println!(
                "Insert request -> table: {}, rows: {:?}",
                payload.table_name, normalized_records
            );

            if let Err(err) = db::store_records(&payload.table_name, &normalized_records) {
                eprintln!("Failed to persist record: {err}");
                return Response::text("Failed to store record");
            }

            Response::text(format!(
                "Received insert for {} with {} record(s)",
                payload.table_name,
                normalized_records.len()
            ))
        }
        Err(err) => Response::text(format!("Invalid JSON payload: {err}")),
    }
}

fn select_all(req: &Request) -> Response {
    match parse_table_param(req.query.as_str()) {
        Some(table) => match db::read_table(&table) {
            Ok(rows) => {
                let json = json!(rows);
                Response::text(json.to_string())
            }
            Err(err) => Response::text(format!("Failed to read table: {err}")),
        },
        None => Response::text("Missing table query parameter"),
    }
}

#[derive(Deserialize)]
struct InsertPayload {
    table_name: String,
    data: DataPayload,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DataPayload {
    Single(Map<String, Value>),
    Multiple(Vec<Map<String, Value>>),
}

impl DataPayload {
    fn into_vec(self) -> Vec<Map<String, Value>> {
        match self {
            DataPayload::Single(map) => vec![map],
            DataPayload::Multiple(list) => list,
        }
    }
}

fn value_to_string(value: Value) -> String {
    match value {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

fn parse_table_param(query: &str) -> Option<String> {
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("").trim();
        let value = parts.next().unwrap_or("").trim();
        if key == "table" && !value.is_empty() {
            return Some(percent_decode(value));
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    percent_decode_str(input)
        .decode_utf8()
        .map(|cow| cow.to_string())
        .unwrap_or_else(|_| input.to_string())
}

#[cfg(test)]
#[path = "tests/main_tests.rs"]
mod main_tests;

