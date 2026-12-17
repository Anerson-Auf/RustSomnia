use super::*;
use serde::de::{Error as _, MapAccess, Visitor};
use std::io::Read;

const BAD: &str = "Use CSV with headers or a JSON array of flat objects";
const LIMIT: &str = "Use 1–10000 rows, up to 64 columns and 100000 cells";
const SIZE: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub(super) struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

struct Object(Vec<(String, String)>);
impl<'de> serde::Deserialize<'de> for Object {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Flat;
        impl<'de> Visitor<'de> for Flat {
            type Value = Object;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("flat object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Object, M::Error> {
                let mut fields = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, serde_json::Value>()? {
                    if fields.len() >= 64 {
                        return Err(M::Error::custom(LIMIT));
                    }
                    let value = match value {
                        serde_json::Value::String(s) => s,
                        serde_json::Value::Number(_) | serde_json::Value::Bool(_) => {
                            value.to_string()
                        }
                        _ => return Err(M::Error::custom(BAD)),
                    };
                    fields.push((key, value));
                }
                fields.sort_unstable_by(|a, b| a.0.cmp(&b.0));
                Ok(Object(fields))
            }
        }
        d.deserialize_map(Flat)
    }
}
impl Table {
    fn push(&mut self, values: Vec<String>) -> Result<(), &'static str> {
        let width = self.columns.len();
        if self.rows.len() >= 10000
            || !(1..=64).contains(&width)
            || (self.rows.len() + 1) * width > 100000
        {
            return Err(LIMIT);
        }
        if values.len() != width || values.iter().any(|s| s.len() > 16384 || s.contains('\0')) {
            return Err(BAD);
        }
        self.rows.push(values);
        Ok(())
    }
    fn parse(bytes: &[u8], json: bool) -> Result<Self, &'static str> {
        if bytes.len() > SIZE {
            return Err("Choose a data file up to 4 MiB");
        }
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        let mut table = Self {
            columns: Vec::new(),
            rows: Vec::new(),
        };
        if json {
            struct Rows<'a>(&'a mut Table);
            impl<'de> Visitor<'de> for Rows<'_> {
                type Value = ();
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("array of objects")
                }
                fn visit_seq<S: serde::de::SeqAccess<'de>>(
                    self,
                    mut seq: S,
                ) -> Result<(), S::Error> {
                    while let Some(Object(fields)) = seq.next_element()? {
                        let (keys, values): (Vec<_>, Vec<_>) = fields.into_iter().unzip();
                        if self.0.rows.is_empty() {
                            self.0.columns = keys;
                        } else if keys != self.0.columns {
                            return Err(S::Error::custom(BAD));
                        }
                        self.0.push(values).map_err(S::Error::custom)?;
                    }
                    Ok(())
                }
            }
            let mut reader = serde_json::Deserializer::from_slice(bytes);
            serde::Deserializer::deserialize_seq(&mut reader, Rows(&mut table)).map_err(|_| BAD)?;
            reader.end().map_err(|_| BAD)?;
        } else {
            let mut reader = csv::Reader::from_reader(bytes);
            if reader.headers().map_err(|_| BAD)?.len() > 64 {
                return Err(LIMIT);
            }
            table.columns = reader
                .headers()
                .map_err(|_| BAD)?
                .iter()
                .map(|s| s.trim().to_owned())
                .collect();
            for record in reader.records() {
                let row = record.map_err(|_| BAD)?;
                table.push(row.iter().map(str::to_owned).collect())?;
            }
        }
        let mut unique = HashSet::new();
        if table.rows.is_empty() {
            return Err(LIMIT);
        }
        if table.columns.iter().any(|c| {
            c.trim().is_empty()
                || c.len() > 100
                || c.chars().any(char::is_control)
                || !unique.insert(c)
        }) {
            return Err("Use unique, nonempty column names");
        }
        Ok(table)
    }
    pub(super) fn read(path: &std::path::Path) -> Result<Self, &'static str> {
        let json = match path.extension().and_then(|s| s.to_str()) {
            Some(s) if s.eq_ignore_ascii_case("json") => true,
            Some(s) if s.eq_ignore_ascii_case("csv") => false,
            _ => return Err(BAD),
        };
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(SIZE as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| "Cannot read data file")?;
        Self::parse(&bytes, json)
    }
}

#[derive(Clone)]
pub(super) struct Inputs {
    table: Arc<Table>,
    names: Vec<String>,
    rows: Vec<usize>,
    session: Uuid,
}
impl Inputs {
    pub(super) fn new(
        table: Arc<Table>,
        names: Vec<String>,
        targets: usize,
        iterations: usize,
    ) -> Result<Self, &'static str> {
        let mut unique = HashSet::new();
        if names.len() != table.columns.len()
            || names.iter().any(|n| {
                n.is_empty()
                    || n.len() > 80
                    || !n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    || !unique.insert(n)
            })
        {
            return Err("Assign a unique name to each column using letters, digits or underscores");
        }
        let total = targets
            .saturating_mul(iterations)
            .saturating_mul(table.rows.len());
        if !(1..=10000).contains(&total) {
            return Err("Use 1–10,000 requests per run");
        }
        let rows = (0..total)
            .map(|i| (i / targets) % table.rows.len())
            .collect();
        Ok(Self {
            table,
            names,
            rows,
            session: Uuid::new_v4(),
        })
    }
    pub(super) fn row(&self, i: usize) -> usize {
        self.rows[i]
    }
    pub(super) fn retry(&mut self, numbers: impl Iterator<Item = usize>) {
        self.rows = numbers.map(|n| self.rows[n - 1]).collect();
    }
    fn bind(&self, index: usize, env: &mut Option<Environment>) {
        let e = env.get_or_insert_with(|| Environment {
            id: self.session,
            name: "Runner".into(),
            variables: HashMap::new(),
        });
        for (name, value) in self.names.iter().zip(&self.table.rows[self.rows[index]]) {
            e.variables.insert(
                format!("row.{name}"),
                EnvironmentValue {
                    value: value.clone(),
                    enabled: true,
                    secret: true,
                },
            );
        }
    }
}

impl Plan {
    pub(super) fn for_row(self: &Arc<Self>, index: usize) -> Arc<Self> {
        let Some(data) = &self.inputs else {
            return self.clone();
        };
        let mut step = (**self).clone();
        data.bind(index, &mut step.env);
        Arc::new(step)
    }
}

// Row variables are for request data, not for selecting a server.
pub(super) fn check_destination(r: &Request) -> Result<(), &'static str> {
    let uses_row = |s: &str| {
        s.split("{{")
            .skip(1)
            .any(|s| s.trim_start().starts_with("row."))
    };
    let authority = r.url.split_once("://").map_or(r.url.as_str(), |(_, s)| s);
    if uses_row(authority.split(['/', '?', '#']).next().unwrap_or_default())
        || r.headers.entries.iter().any(|h| {
            h.enabled
                && (uses_row(&h.name) || h.name.eq_ignore_ascii_case("host") && uses_row(&h.value))
        })
    {
        return Err("Keep input variables out of the server address");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_quoting_multiline_and_bom() {
        let t = Table::parse(
            b"\xef\xbb\xbfsku,note\r\n42,\"yes, please\nokay\"\r\n43,a",
            false,
        )
        .unwrap();
        assert_eq!(t.columns, ["sku", "note"]);
        assert_eq!(t.rows[0], ["42", "yes, please\nokay"]);
        assert_eq!(t.rows.len(), 2);
    }
    #[test]
    fn json_is_flat_rectangular_and_unique() {
        let t = Table::parse(br#"[{"sku":2,"flag":true},{"flag":false,"sku":3}]"#, true).unwrap();
        assert_eq!(t.columns, ["flag", "sku"]);
        assert_eq!(t.rows[1], ["false", "3"]);
        for v in [
            r#"[{"a":1,"a":2}]"#,
            r#"[{"a":1},{"b":2}]"#,
            r#"[{"a":null}]"#,
            r#"[{"a":[]}]"#,
            "[]",
            "[{}]",
            "[7]",
        ] {
            assert!(Table::parse(v.as_bytes(), true).is_err());
        }
        for v in ["a,a\n1,2", "a,b\n1", "a\n", ",b\n2,3"] {
            assert!(Table::parse(v.as_bytes(), false).is_err());
        }
        assert!(Table::parse(&vec![0; SIZE + 1], false).is_err());
    }
    #[test]
    fn retries_keep_the_original_rows_across_iterations() {
        let table = Arc::new(Table::parse(b"order id\nfirst\nsecond\nthird", false).unwrap());
        let names = vec!["id".into()];
        assert!(Inputs::new(table.clone(), names.clone(), 5000, 1).is_err());
        let mut data = Inputs::new(table, names, 2, 2).unwrap();
        assert_eq!(data.rows, [0, 0, 1, 1, 2, 2, 0, 0, 1, 1, 2, 2]);
        data.retry([3, 6, 8].into_iter());
        assert_eq!(data.rows, [1, 2, 0]);
        data.retry([2].into_iter());
        let mut env = None;
        data.bind(0, &mut env);
        let env = env.unwrap();
        assert!(env.variables["row.id"].secret);
        let mut req = transfer::blank();
        req.url = "https://example.test/items/{{row.id}}".into();
        check_destination(&req).unwrap();
        assert_eq!(
            insomnia_application::request_preparation::RequestPreparation::prepare(
                &req,
                Some(&env)
            )
            .unwrap()
            .url,
            "https://example.test/items/third"
        );
        req.url = "https://{{ row.id }}/".into();
        assert!(check_destination(&req).is_err());
    }
}
