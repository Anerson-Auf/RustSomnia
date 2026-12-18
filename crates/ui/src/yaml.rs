use serde_json::Value;

pub(crate) fn parse(bytes: &[u8]) -> Result<Value, serde_saphyr::Error> {
    let options = serde_saphyr::options! {
        strict_booleans: true,
        reject_unsupported_tags: true,
        with_snippet: false,
        emit_comments: false,
        budget: serde_saphyr::budget! {
            max_documents: 1,
            max_depth: 64,
            max_total_scalar_bytes: 16 * 1024 * 1024,
            max_recorded_anchor_bytes: 16 * 1024 * 1024,
        },
    };
    serde_saphyr::from_slice_with_options(bytes, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_exported_strings_without_coercing_their_types() {
        let doc = serde_json::json!({"values":["001", "true", "off", "null", "3.1.0", ""]});
        let yaml = serde_saphyr::to_string(&doc).unwrap();
        assert_eq!(parse(yaml.as_bytes()).unwrap(), doc);
    }

    #[test]
    fn rejects_duplicates_multiple_documents_and_external_tags() {
        for input in [
            "host: first\nhost: second",
            "host: first\n---\nhost: second",
            "host: !include settings.yml",
        ] {
            assert!(parse(input.as_bytes()).is_err(), "{input}");
        }
    }

    #[test]
    fn rejects_excessive_depth_and_cyclic_aliases() {
        let deep = format!("{}1{}", "[".repeat(90), "]".repeat(90));
        assert!(parse(deep.as_bytes()).is_err());
        assert!(parse(b"items: &a [*a]").is_err());
        let aliases = format!("root: &a text\nitems: [{}]", "*a,".repeat(200));
        assert!(parse(aliases.as_bytes()).is_err());
    }

    #[test]
    fn contract_diagnostics_keep_positions_without_input_values() {
        let Err(error) = crate::contracts::Contract::parse(
            b"openapi: 3.1.0\npaths: {}\npaths: {private-value: {}}",
        ) else {
            panic!("duplicate path map accepted")
        };
        assert!(
            error.starts_with("Invalid specification at line 3, column "),
            "{error}"
        );
        assert!(!error.contains("private-value"));
    }
}
