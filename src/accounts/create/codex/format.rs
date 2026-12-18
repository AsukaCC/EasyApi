use serde_json::Value;

fn flatten(value: Value, rows: &mut Vec<Value>) {
    if let Value::Array(items) = value {
        for item in items {
            flatten(item, rows);
        }
    } else {
        rows.push(value);
    }
}

fn stream(text: &str, rows: &mut Vec<Value>) -> Result<(), serde_json::Error> {
    for value in serde_json::Deserializer::from_str(text).into_iter::<Value>() {
        flatten(value?, rows);
    }
    Ok(())
}

pub(super) fn entries<'a>(contents: impl Iterator<Item = &'a str>) -> Result<Vec<Value>, String> {
    let mut rows = Vec::new();
    for text in contents.map(str::trim).filter(|s| !s.is_empty()) {
        let start = rows.len();
        if text.starts_with(['{', '[']) {
            match stream(text, &mut rows) {
                Ok(()) => continue,
                Err(e) if !text.contains('\n') => {
                    return Err(format!(
                        "JSON 解析失败 (行 {}，列 {})",
                        e.line(),
                        e.column()
                    ));
                }
                Err(_) => rows.truncate(start),
            }
        }
        for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if line.starts_with(['{', '[']) {
                let index = rows.len() - start + 1;
                stream(line, &mut rows)
                    .map_err(|e| format!("第 {index} 行 JSON 解析失败 (列 {})", e.column()))?;
            } else {
                rows.push(line.into());
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn streams_flatten_across_files_and_retry_mixed_lines_without_duplicate_prefix() {
        let rows = entries(["[[1,2],3] {}", "{}\nopaque\n[{},[]]", " "].into_iter()).unwrap();
        assert_eq!(
            rows,
            vec![
                json!(1),
                json!(2),
                json!(3),
                json!({}),
                json!({}),
                json!("opaque"),
                json!({})
            ]
        );
        let error = entries(["fixture\n{\"secret-fixture\":"].into_iter()).unwrap_err();
        assert!(error.contains("第 2 行"));
        assert!(!error.contains("secret-fixture"));
    }
}
