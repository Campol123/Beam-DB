use parquet::basic::{Compression, Repetition, Type as PhysicalType};
use parquet::column::writer::ColumnWriter;
use parquet::data_type::ByteArray;
use parquet::file::properties::WriterProperties;
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::file::writer::SerializedFileWriter;
use parquet::record::Field;
use parquet::schema::types::{Type, TypePtr};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;

/// Persist one or more logical records into a table-specific Parquet file.
/// Each unique key becomes its own UTF-8 column; new keys update the schema,
/// and missing keys are written as NULLs.
pub fn store_records(
    table_name: &str,
    records: &[BTreeMap<String, String>],
) -> io::Result<()> {
    if records.is_empty() {
        return Ok(());
    }

    let data_dir = Path::new("data");
    fs::create_dir_all(data_dir)?;
    let path = data_dir.join(format!("{table_name}.parquet"));

    let mut rows = if path.exists() {
        read_existing_rows(&path)?
    } else {
        Vec::new()
    };

    rows.extend_from_slice(records);
    let columns = collect_columns(&rows);
    write_rows(&path, &columns, &rows)
}

pub fn read_table(table_name: &str) -> io::Result<Vec<BTreeMap<String, String>>> {
    let path = Path::new("data").join(format!("{table_name}.parquet"));
    if !path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Table {table_name} not found"),
        ));
    }
    read_existing_rows(&path)
}

fn collect_columns(rows: &[BTreeMap<String, String>]) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for row in rows {
        keys.extend(row.keys().cloned());
    }
    keys.into_iter().collect()
}

fn read_existing_rows(path: &Path) -> io::Result<Vec<BTreeMap<String, String>>> {
    let file = File::open(path)?;
    let reader = SerializedFileReader::new(file).map_err(to_io_error)?;
    let mut rows = Vec::new();
    let mut iter = reader.get_row_iter(None).map_err(to_io_error)?;

    while let Some(record) = iter.next() {
        let row = record.map_err(to_io_error)?;
        rows.push(row_to_map(&row)?);
    }

    Ok(rows)
}

fn row_to_map(row: &parquet::record::Row) -> io::Result<BTreeMap<String, String>> {
    // Backward compatibility: handle legacy single "payload" column with JSON.
    if row.len() == 1 {
        if let Some((name, field)) = row.get_column_iter().next() {
            if name == "payload" {
                if let Some(json) = field_to_string(field) {
                    return parse_json_payload(&json);
                }
            }
        }
    }

    let mut map = BTreeMap::new();
    for (name, field) in row.get_column_iter() {
        if let Some(value) = field_to_string(field) {
            map.insert(name.clone(), value);
        }
    }

    Ok(map)
}

fn parse_json_payload(payload: &str) -> io::Result<BTreeMap<String, String>> {
    let value: Value =
        serde_json::from_str(payload).map_err(|err| io::Error::new(io::ErrorKind::Other, err))?;
    match value {
        Value::Object(obj) => Ok(obj
            .into_iter()
            .map(|(k, v)| (k, json_value_to_string(v)))
            .collect()),
        _ => Ok(BTreeMap::new()),
    }
}

fn field_to_string(field: &Field) -> Option<String> {
    match field {
        Field::Null => None,
        Field::Str(value) => Some(value.clone()),
        Field::Bool(value) => Some(value.to_string()),
        Field::Byte(value) => Some(value.to_string()),
        Field::Short(value) => Some(value.to_string()),
        Field::Int(value) => Some(value.to_string()),
        Field::Long(value) => Some(value.to_string()),
        Field::UByte(value) => Some(value.to_string()),
        Field::UShort(value) => Some(value.to_string()),
        Field::UInt(value) => Some(value.to_string()),
        Field::ULong(value) => Some(value.to_string()),
        Field::Float16(value) => Some(value.to_string()),
        Field::Float(value) => Some(value.to_string()),
        Field::Double(value) => Some(value.to_string()),
        Field::Decimal(value) => Some(format!("{value:?}")),
        Field::Bytes(bytes) => Some(String::from_utf8_lossy(bytes.data()).to_string()),
        Field::TimestampMillis(value) => Some(value.to_string()),
        Field::TimestampMicros(value) => Some(value.to_string()),
        Field::Date(value) => Some(value.to_string()),
        Field::Group(_) | Field::ListInternal(_) | Field::MapInternal(_) => None,
    }
}

fn json_value_to_string(value: Value) -> String {
    match value {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

fn write_rows(
    path: &Path,
    columns: &[String],
    rows: &[BTreeMap<String, String>],
) -> io::Result<()> {
    let file = File::create(path)?;
    let schema = schema_for_columns(columns);
    let props = Arc::new(
        WriterProperties::builder()
            .set_compression(Compression::SNAPPY)
            .build(),
    );
    let mut writer =
        SerializedFileWriter::new(file, schema, props).map_err(to_io_error)?;

    {
        let mut row_group = writer.next_row_group().map_err(to_io_error)?;
        let mut column_idx = 0;

        while let Some(mut col_writer) = row_group.next_column().map_err(to_io_error)? {
            let column_name = &columns[column_idx];
            column_idx += 1;

            match col_writer.untyped() {
                ColumnWriter::ByteArrayColumnWriter(ref mut typed_writer) => {
                    let mut def_levels = Vec::with_capacity(rows.len());
                    let mut values = Vec::new();

                    for row in rows {
                        if let Some(value) = row.get(column_name) {
                            def_levels.push(1);
                            values.push(ByteArray::from(value.as_str()));
                        } else {
                            def_levels.push(0);
                        }
                    }

                    typed_writer
                        .write_batch(&values, Some(&def_levels), None)
                        .map_err(to_io_error)?;
                }
                _ => unreachable!("schema guarantees UTF-8 columns"),
            }

            col_writer.close().map_err(to_io_error)?;
        }

        row_group.close().map_err(to_io_error)?;
    }

    writer.close().map_err(to_io_error)?;
    Ok(())
}

fn schema_for_columns(columns: &[String]) -> TypePtr {
    let fields = columns
        .iter()
        .map(|name| {
            Arc::new(
                Type::primitive_type_builder(name, PhysicalType::BYTE_ARRAY)
                    .with_repetition(Repetition::OPTIONAL)
                    .with_converted_type(parquet::basic::ConvertedType::UTF8)
                    .build()
                    .expect("valid column"),
            )
        })
        .collect();

    Type::group_type_builder("schema")
        .with_fields(fields)
        .build()
        .expect("valid schema")
        .into()
}

fn to_io_error(err: parquet::errors::ParquetError) -> io::Error {
    io::Error::new(io::ErrorKind::Other, err.to_string())
}

#[cfg(test)]
#[path = "tests/db_tests.rs"]
mod db_tests;

