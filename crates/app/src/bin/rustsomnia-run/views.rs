use insomnia_ui::workspace_view::batch::Dataset;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

const BAD: &str = "Expected --postman-view ALIAS=DATASET_ID/VIEW";
const FAIL: &str = "Cannot load the saved Postman view. Check the CLI and its login";
const LIMIT: u64 = 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

pub(super) struct View {
    pub alias: String,
    dataset: String,
    name: String,
}

impl View {
    pub fn parse(arg: &str) -> Result<Self> {
        let (alias, part) = arg.split_once('=').ok_or(BAD)?;
        let (dataset, name) = part.split_once('/').ok_or(BAD)?;
        if !uuid::Uuid::try_parse(dataset)
            .is_ok_and(|id| id.hyphenated().to_string().eq_ignore_ascii_case(dataset))
            || [alias, name].iter().any(|key| {
                key.is_empty()
                    || key.len() > 128
                    || key.starts_with('-')
                    || key.contains(['/', '\\'])
                    || key.chars().any(char::is_control)
            })
        {
            return Err(BAD);
        }
        Ok(Self {
            alias: alias.into(),
            dataset: dataset.to_ascii_lowercase(),
            name: name.into(),
        })
    }

    pub fn validate(
        views: &[Self],
        program: &Path,
        datasets: &std::collections::HashMap<String, Dataset>,
    ) -> Result<()> {
        for (i, view) in views.iter().enumerate() {
            if datasets.contains_key(&view.alias)
                || views[..i].iter().any(|prev| {
                    prev.alias == view.alias
                        && (prev.dataset != view.dataset || prev.name == view.name)
                })
            {
                return Err("Use distinct view names from one dataset per alias");
            }
        }
        if !program.is_absolute() {
            return Err(FAIL);
        }
        #[cfg(windows)]
        if !program
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            || program.starts_with(r"\\")
        {
            return Err(FAIL);
        }
        if !program.is_file() {
            return Err(FAIL);
        }
        Ok(())
    }

    pub async fn load(&self, program: &Path, dataset: &mut Dataset) -> Result<()> {
        let mut cmd = Command::new(program);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        cmd.env_clear();
        for name in [
            "HOME",
            "USERPROFILE",
            "PATH",
            "APPDATA",
            "LOCALAPPDATA",
            "SystemRoot",
            "TEMP",
            "TMP",
            "XDG_CONFIG_HOME",
            "LANG",
        ] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        let mut child = cmd
            .args([
                "dataset",
                "view",
                "run",
                &self.name,
                "--dataset",
                &self.dataset,
                "--json",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| FAIL)?;
        let bytes = tokio::time::timeout(Duration::from_secs(30), async {
            let mut out = Vec::new();
            child
                .stdout
                .take()
                .ok_or(FAIL)?
                .take(LIMIT + 1)
                .read_to_end(&mut out)
                .await
                .map_err(|_| FAIL)?;
            if out.len() as u64 > LIMIT {
                return Err("Postman view exceeds 1 MiB");
            }
            if !child.wait().await.map_err(|_| FAIL)?.success() {
                return Err(FAIL);
            }
            Ok(out)
        })
        .await
        .map_err(|_| "Postman view timed out")??;
        dataset.add_view(&self.name, &bytes)
    }
}

#[test]
fn rejects_alias_collisions_before_launching_the_cli() {
    let path = std::env::current_exe().unwrap();
    let mut existing = std::collections::HashMap::new();
    let order = || View::parse("shop=00000000-0000-4000-abcd-000000000001/orders").unwrap();
    let product = || View::parse("shop=00000000-0000-4000-abcd-000000000001/products").unwrap();
    let other = View::parse("shop=00000000-0000-4000-abcd-000000000002/items").unwrap();
    assert!(View::validate(&[order(), product()], &path, &existing).is_ok());
    assert!(View::validate(&[order(), order()], &path, &existing).is_err());
    assert!(View::validate(&[order(), other], &path, &existing).is_err());
    existing.insert("shop".to_owned(), Dataset::default());
    assert!(View::validate(&[order()], &path, &existing).is_err());
}

#[test]
fn view_references_are_cloud_ids_and_single_arguments() {
    let id = "00000000-0000-4000-abcd-000000000001";
    let view = View::parse(&format!("shop={id}/active shoppers")).unwrap();
    assert_eq!(view.name, "active shoppers");
    for invalid in [
        "shop=../local",
        &format!("shop={id}/--debug"),
        &format!("shop={id}/nested/view"),
    ] {
        assert!(View::parse(invalid).is_err());
    }
}
