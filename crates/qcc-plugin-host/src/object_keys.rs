//! The names of the values in one table of a file, for the `files.keys` import: a
//! plugin learns which entries a file has without being handed their values.

/// The keys of `table`, a top-level key of the document, or of the document itself.
/// Empty when there is no such table. `toml` says how the text is read; else JSON.
///
/// # Errors
///
/// When the text does not parse. The message names no part of the text.
pub fn object_keys(text: &str, toml: bool, table: Option<&str>) -> Result<Vec<String>, String> {
    if toml {
        // The parser's own message quotes the line it failed on, which may hold a
        // secret.
        let document: toml::Table = text.parse().map_err(|_| "it is not valid TOML".to_owned())?;
        let found = match table {
            Some(table) => document.get(table).and_then(toml::Value::as_table),
            None => Some(&document),
        };
        return Ok(found.map(|table| table.keys().cloned().collect()).unwrap_or_default());
    }
    let document: serde_json::Value =
        serde_json::from_str(text).map_err(|_| "it is not valid JSON".to_owned())?;
    let found = match table {
        Some(table) => document.get(table),
        None => Some(&document),
    };
    Ok(found
        .and_then(serde_json::Value::as_object)
        .map(|object| object.keys().cloned().collect())
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_names_of_a_table_come_out() {
        let json = r#"{"token": "s3cret", "projects": {"/b": {"key": "s3cret"}, "/a": {}}}"#;
        assert_eq!(object_keys(json, false, Some("projects")).unwrap(), ["/a", "/b"]);
        assert_eq!(object_keys(json, false, None).unwrap(), ["projects", "token"]);
        assert!(object_keys(json, false, Some("token")).unwrap().is_empty());
        assert!(object_keys(json, false, Some("missing")).unwrap().is_empty());

        let toml = "key = 's3cret'\n[projects.\"/a b\"]\ntrust_level = 'trusted'\n";
        assert_eq!(object_keys(toml, true, Some("projects")).unwrap(), ["/a b"]);
        assert!(object_keys(toml, true, Some("missing")).unwrap().is_empty());
    }

    #[test]
    fn a_broken_file_is_not_quoted() {
        for toml in [false, true] {
            let error = object_keys("token = s3cret {", toml, None).unwrap_err();
            assert!(!error.contains("s3cret"), "{error}");
        }
    }
}
