use crate::{
    activity,
    planner::{
        self,
        analytics::{self, Period},
    },
};
use rusqlite::{types::ValueRef, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{BufWriter, Write},
    path::Path,
};

use super::{err, file_error};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Export {
    Personal,
    StatisticsJson { from: String, to: String },
    StatisticsCsv { from: String, to: String },
    Templates,
}

impl Export {
    pub fn extension(&self) -> &'static str {
        if matches!(self, Self::StatisticsCsv { .. }) {
            "csv"
        } else {
            "json"
        }
    }

    pub fn base(&self) -> &'static str {
        match self {
            Self::Personal => "lifecontrol-data",
            Self::Templates => "lifecontrol-templates",
            _ => "lifecontrol-statistics",
        }
    }
}

fn sql_value(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(value) => json!(value),
        ValueRef::Real(value) => json!(value),
        ValueRef::Text(value) => json!(String::from_utf8_lossy(value)),
        ValueRef::Blob(value) => {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let mut hex = String::with_capacity(value.len() * 2);
            for byte in value {
                hex.push(HEX[(byte >> 4) as usize] as char);
                hex.push(HEX[(byte & 15) as usize] as char);
            }
            json!({"encoding":"hex","data":hex})
        }
    }
}

fn personal(db: &Connection, out: &mut impl Write) -> Result<(), String> {
    let version: usize = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(err)?;
    let mut list=db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*' ORDER BY name").map_err(err)?;
    let names = list
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    write!(
        out,
        "{{\"format\":\"lifecontrol-data\",\"version\":1,\"schema\":{version},\"tables\":{{"
    )
    .map_err(file_error)?;
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.write_all(b",").map_err(file_error)?;
        }
        serde_json::to_writer(&mut *out, name).map_err(err)?;
        out.write_all(b":[").map_err(file_error)?;
        let mut query = db
            .prepare(&format!("SELECT * FROM \"{}\"", name.replace('"', "\"\"")))
            .map_err(err)?;
        let columns: Vec<String> = query.column_names().map(str::to_string).collect();
        let mut rows = query.query([]).map_err(err)?;
        let mut comma = false;
        while let Some(row) = rows.next().map_err(err)? {
            if comma {
                out.write_all(b",").map_err(file_error)?;
            }
            let values = columns
                .iter()
                .enumerate()
                .map(|(i, name)| row.get_ref(i).map(|value| (name.clone(), sql_value(value))))
                .collect::<Result<serde_json::Map<String, Value>, _>>()
                .map_err(err)?;
            serde_json::to_writer(&mut *out, &values).map_err(err)?;
            comma = true;
        }
        out.write_all(b"]").map_err(file_error)?;
    }
    out.write_all(b"}}\n").map_err(file_error)
}

fn reports(
    db: &Connection,
    from: String,
    to: String,
    zone: &str,
    now: i64,
) -> Result<(Value, Value), String> {
    let report = analytics::report(
        db,
        Period::Custom {
            from: from.clone(),
            to: to.clone(),
        },
        zone,
        now,
    )?;
    let mut observed =
        serde_json::to_value(activity::report(db, zone, &from, &to, None)?).map_err(err)?;
    if let Some(fields) = observed.as_object_mut() {
        fields.remove("segments");
        fields.remove("next_before");
    }
    Ok((serde_json::to_value(report).map_err(err)?, observed))
}

fn csv_field(raw: &str) -> String {
    let mut cell = String::from("\"");
    if raw
        .trim_start_matches(' ')
        .starts_with(['=', '+', '-', '@', '\t', '\r', '\n'])
    {
        cell.push('\'');
    }
    cell.push_str(&raw.replace('"', "\"\""));
    cell.push('"');
    cell
}

fn csv(out: &mut impl Write, from: &str, to: &str, rows: (&Value, &Value)) -> Result<(), String> {
    out.write_all(b"\xef\xbb\xbfsource,from,to,metric,label,value\r\n")
        .map_err(file_error)?;
    let (plan, observed) = rows;
    let mut row = |source: &str,
                   range_from: &str,
                   range_to: &str,
                   metric: &str,
                   label: &str,
                   value: &Value|
     -> Result<(), String> {
        let columns = [source, range_from, range_to, metric, label]
            .map(csv_field)
            .join(",");
        if value.is_null() || value.is_object() || value.is_array() {
            return Ok(());
        }
        let data = if let Some(value) = value.as_str() {
            csv_field(value)
        } else {
            value.to_string()
        };
        write!(out, "{columns},{data}\r\n").map_err(file_error)
    };
    for (source, values) in [
        ("discipline", &plan["totals"]),
        ("study", &plan["study"]),
        ("sleep", &plan["sleep"]),
        ("activity", &observed["current"]),
    ] {
        if let Some(metrics) = values.as_object() {
            for (key, value) in metrics {
                row(source, from, to, key, "", value)?;
            }
        }
    }
    let before = (&observed["previous_from"], &observed["previous_to"]);
    if let (Some(a), Some(b), Some(metrics)) = (
        before.0.as_str(),
        before.1.as_str(),
        observed["previous"].as_object(),
    ) {
        for (key, value) in metrics {
            row("activity_previous", a, b, key, "", value)?;
        }
    }
    for (source, values) in [
        ("activity_app", &observed["apps"]),
        ("activity_category", &observed["categories"]),
    ] {
        if let Some(items) = values.as_array() {
            for item in items {
                row(
                    source,
                    from,
                    to,
                    "duration_ms",
                    item["name"].as_str().unwrap_or_default(),
                    &item["ms"],
                )?;
            }
        }
    }
    if let Some(days) = observed["days"].as_array() {
        for day in days {
            let start = day["date"].as_str().unwrap_or(from);
            let end = day["through"].as_str().unwrap_or(to);
            for field in ["active_ms", "idle_ms"] {
                row("activity_trend", start, end, field, "", &day[field])?;
            }
        }
    }
    if let Some(days) = plan["trend"].as_array() {
        for day in days {
            if let Some(metrics) = day.as_object() {
                for (field, value) in metrics
                    .iter()
                    .filter(|(_, value)| value.is_number() || value.is_boolean())
                {
                    row(
                        "discipline_trend",
                        day["from"].as_str().unwrap_or(from),
                        day["to"].as_str().unwrap_or(to),
                        field,
                        "",
                        value,
                    )?;
                }
            }
        }
    }
    Ok(())
}

pub fn export(
    db: &Connection,
    destination: &Path,
    kind: Export,
    zone: &str,
    now: i64,
) -> Result<(), String> {
    let directory = destination.parent().ok_or("Выбери папку для экспорта")?;
    let mut output = tempfile::Builder::new()
        .prefix(".lifecontrol-export-")
        .suffix(".part")
        .tempfile_in(directory)
        .map_err(file_error)?;
    let tx = db.unchecked_transaction().map_err(err)?;
    {
        let mut out = BufWriter::new(output.as_file_mut());
        match kind {
            Export::Personal => personal(&tx, &mut out)?,
            Export::Templates => out
                .write_all(planner::export(&tx, None)?.as_bytes())
                .map_err(file_error)?,
            Export::StatisticsJson { from, to } => {
                let (plan, activity) = reports(&tx, from, to, zone, now)?;
                serde_json::to_writer_pretty(&mut out,&json!({
                    "format":"lifecontrol-statistics","version":1,"discipline":plan,"activity":activity,
                })).map_err(err)?;
            }
            Export::StatisticsCsv { from, to } => {
                let (plan, activity) = reports(&tx, from.clone(), to.clone(), zone, now)?;
                csv(&mut out, &from, &to, (&plan, &activity))?;
            }
        }
        out.flush().map_err(file_error)?;
    }
    tx.commit().map_err(err)?;
    output.as_file().sync_all().map_err(file_error)?;
    output
        .persist_noclobber(destination)
        .map_err(|error| file_error(error.error))?;
    Ok(())
}
