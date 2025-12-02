use super::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

struct TestTable {
    name: String,
}

impl TestTable {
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

impl Drop for TestTable {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path());
    }
}

#[test]
fn collect_columns_returns_sorted_unique_keys() {
    let mut row1 = BTreeMap::new();
    row1.insert("name".to_string(), "Alice".to_string());
    row1.insert("age".to_string(), "30".to_string());

    let mut row2 = BTreeMap::new();
    row2.insert("city".to_string(), "Paris".to_string());

    let mut row3 = BTreeMap::new();
    row3.insert("name".to_string(), "Bob".to_string());

    let rows = vec![row1, row2, row3];

    let columns = collect_columns(&rows);
    assert_eq!(
        columns,
        vec!["age".to_string(), "city".to_string(), "name".to_string()]
    );
}

#[test]
fn json_value_to_string_matches_json_macro_output() {
    assert_eq!(json_value_to_string(json!("hello")), "hello");
    assert_eq!(json_value_to_string(json!(42)), "42");
    assert_eq!(json_value_to_string(json!(true)), "true");
    assert_eq!(json_value_to_string(json!(null)), "null");
    assert_eq!(
        json_value_to_string(json!({"k": "v"})),
        r#"{"k":"v"}"#
    );
}

#[test]
fn store_records_round_trip_reads_back_written_rows() {
    let table = TestTable::new("roundtrip");

    let mut alice = BTreeMap::new();
    alice.insert("name".into(), "Alice".into());
    alice.insert("age".into(), "30".into());

    let mut bob = BTreeMap::new();
    bob.insert("name".into(), "Bob".into());

    let mut charlie = BTreeMap::new();
    charlie.insert("name".into(), "Charlie".into());
    charlie.insert("city".into(), "Paris".into());

    store_records(table.name(), &[alice.clone()]).expect("write alice");
    store_records(table.name(), &[bob.clone()]).expect("write bob");
    store_records(table.name(), &[charlie.clone()]).expect("write charlie");

    let rows = read_table(table.name()).expect("read rows");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], alice);
    assert_eq!(rows[1], bob);
    assert_eq!(rows[2], charlie);
    assert!(rows[0].get("city").is_none());
    assert_eq!(rows[2].get("city").map(String::as_str), Some("Paris"));
}

#[test]
fn duplicate_rows_are_preserved() {
    let table = TestTable::new("duplicates");

    let mut row = BTreeMap::new();
    row.insert("name".into(), "Alice".into());
    row.insert("city".into(), "Paris".into());

    store_records(table.name(), &[row.clone()]).expect("write first");
    store_records(table.name(), &[row.clone()]).expect("write duplicate");

    let rows = read_table(table.name()).expect("read rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], row);
    assert_eq!(rows[1], row);
}

