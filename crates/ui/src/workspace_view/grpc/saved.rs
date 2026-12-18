use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX: usize = 16 * 1024 * 1024;
type Shelf = BTreeMap<String, Call>;

#[derive(Serialize, Deserialize)]
pub(super) struct Call {
    pub name: String,
    pub address: String,
    pub method: String,
    pub body: String,
    pub deadline: String,
    pub metadata: String,
    descriptor: String,
}

impl Call {
    fn check(&self) -> Result<(), String> {
        if self.body.len() > 1024 * 1024 {
            return Err("Input exceeds 1 MiB".into());
        }
        rpc::CallOptions::parse(&self.metadata, &self.deadline)?;
        let url = url::Url::parse(&self.address).map_err(|_| "Invalid server origin")?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.host().is_none()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
        {
            return Err("Invalid server origin".into());
        }
        Ok(())
    }
    fn restore(self) -> Result<ResultData, String> {
        self.check()?;
        let bytes = B64.decode(&self.descriptor).map_err(|_| "Invalid schema")?;
        let schema = rpc::Schema::from_descriptor(&bytes)?;
        if schema.signature(&self.method).is_none() {
            return Err("Unknown method".into());
        }
        Ok(ResultData::Restored(Box::new((self, schema))))
    }
}

fn read_shelf(text: Option<String>) -> Result<Shelf, String> {
    match text {
        None => Ok(Shelf::new()),
        Some(s) if s.len() <= MAX => {
            serde_json::from_str(&s).map_err(|_| "Cannot read saved calls".into())
        }
        _ => Err("Saved calls exceed 16 MiB".into()),
    }
}

impl Client {
    pub(super) fn saved_controls(&self, cx: &Cx) -> gpui::Div {
        let busy = self.job.is_some();
        row()
            .gap_2()
            .items_center()
            .child(
                div().flex_1().child(
                    Input::new(&self.label)
                        .small()
                        .disabled(busy)
                        .aria_label(tr("Saved call name")),
                ),
            )
            .child(
                btn("rpc-open", tr("Open saved"), "Open saved")
                    .disabled(busy)
                    .on_click(cx.listener(|v, _, w, cx| v.saved_call(false, w, cx))),
            )
            .child(
                btn("rpc-batch", tr("Open in Runner"), "Open in Runner")
                    .disabled(busy || self.selected.is_none())
                    .on_click(cx.listener(|v, _, w, cx| v.queue_rpc(w, cx))),
            )
            .child(
                btn("rpc-store", tr("Save call"), "Save call")
                    .disabled(busy || self.selected.is_none())
                    .on_click(cx.listener(|v, _, w, cx| v.saved_call(true, w, cx))),
            )
    }
}

impl InsomniaAppView {
    fn queue_rpc(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &mut self.grpc else { return };
        if r.job.is_some() {
            return;
        }
        if self.runner.is_some() {
            r.message = tr("Close the current Runner first").into();
            return cx.notify();
        }
        let (Some(schema), Some(method)) = (r.schema.clone(), r.selected.clone()) else {
            return;
        };
        let address = read(&r.address, cx);
        if r.remote.as_ref().is_some_and(|p| p != &address) {
            r.message = tr("Reload reflection for this server").into();
            return cx.notify();
        }
        let call = runner::RpcCall {
            sequence: Default::default(),
            schema,
            address,
            method,
            body: r.input.read(cx).value().to_string(),
            metadata: read(&r.metadata, cx),
            deadline: read(&r.deadline, cx),
        };
        if let Err(e) = call.validate() {
            r.message = tr(&e).to_owned();
            return cx.notify();
        }
        self.close_rpc(w, cx);
        self.open_with_rpc(None, Some(call), w, cx)
    }
    fn saved_call(&mut self, save: bool, w: &mut Window, cx: &mut Cx) {
        let key = format!(
            "grpc-calls-v1/{}/{}",
            self.ws().id,
            self.environment().map(|e| e.id).unwrap_or_default()
        );
        let Some(r) = &mut self.grpc else {
            return;
        };
        if r.job.is_some() {
            return;
        }
        let name = read(&r.label, cx).trim().to_owned();
        if name.len() > 96 || name.chars().any(char::is_control) || save && name.is_empty() {
            r.message = tr("Enter a call name").into();
            return cx.notify();
        }
        let current = if save {
            let (Some(schema), Some(method)) = (r.schema.clone(), r.selected.clone()) else {
                return;
            };
            let address = read(&r.address, cx);
            if r.remote.as_ref().is_some_and(|p| p != &address) {
                r.message = tr("Reload reflection for this server").into();
                return cx.notify();
            }
            let call = Call {
                name: name.clone(),
                address,
                method,
                body: r.input.read(cx).value().to_string(),
                metadata: read(&r.metadata, cx),
                deadline: read(&r.deadline, cx),
                descriptor: String::new(),
            };
            Some((call, schema))
        } else {
            None
        };
        let services = self.services.clone();
        self.rpc_task(w, cx, async move {
            tokio::task::spawn_blocking(move || {
                let mut shelf = read_shelf(services.read_local(&key)?)?;
                if let Some((mut call, schema)) = current {
                    call.check()?;
                    call.descriptor = B64.encode(schema.descriptor()?);
                    shelf.insert(name, call);
                    let text = serde_json::to_string(&shelf).map_err(|_| "Cannot save call")?;
                    if text.len() > MAX || shelf.len() > 64 {
                        return Err("Use up to 64 calls and 16 MiB".into());
                    }
                    services.write_local(&key, text)?;
                    return Ok(ResultData::Stored);
                }
                if name.is_empty() {
                    let names = shelf.keys().cloned().collect::<Vec<_>>().join(", ");
                    return Err(if names.is_empty() {
                        tr("No saved calls").to_owned()
                    } else {
                        names
                    });
                }
                shelf.remove(&name).ok_or("Unknown saved call")?.restore()
            })
            .await
            .map_err(|_| "Saved call interrupted")?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_rebuilds_the_schema_without_reopening_local_files() {
        let dir = tempfile::tempdir().unwrap();
        let proto = dir.path().join("test.proto");
        std::fs::write(
            &proto,
            r#"syntax = "proto3"; message In {} service Test { rpc Fetch(In) returns(In); }"#,
        )
        .unwrap();
        let schema = rpc::local(vec![proto]).unwrap();
        let call = Call {
            name: "test".into(),
            address: "http://127.0.0.1:50051".into(),
            method: "Test/Fetch".into(),
            body: "{}".into(),
            metadata: r#"{"x-user":"qa"}"#.into(),
            deadline: "15".into(),
            descriptor: B64.encode(schema.descriptor().unwrap()),
        };
        let stored = serde_json::to_string(&Shelf::from([("test".into(), call)])).unwrap();
        drop(dir);
        let mut calls = read_shelf(Some(stored)).unwrap();
        let ResultData::Restored(data) = calls.remove("test").unwrap().restore().unwrap() else {
            panic!()
        };
        assert_eq!(data.0.deadline, "15");
        assert_eq!(data.0.metadata, r#"{"x-user":"qa"}"#);
        assert!(data.1.signature("Test/Fetch").is_some());
    }

    #[test]
    fn reject_invalid_or_oversized_saved_data() {
        assert!(read_shelf(Some("invalid".into())).is_err());
        let mut call = Call {
            name: "test".into(),
            address: "http://user@example.test".into(),
            method: "method".into(),
            body: "{}".into(),
            metadata: String::new(),
            deadline: "1".into(),
            descriptor: String::new(),
        };
        assert!(call.check().is_err());
        call.address = "https://example.test".into();
        assert!(call.check().is_ok());
        call.body = "x".repeat(1024 * 1024 + 1);
        assert!(call.check().is_err());
    }
}
