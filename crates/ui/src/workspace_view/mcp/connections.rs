use super::*;

#[derive(serde::Serialize, serde::Deserialize)]
enum Profile {
    Http { address: String },
    Stdio { program: String, args: String },
}

impl Tools {
    pub(super) fn connection_controls(&self, cx: &Cx) -> gpui::Div {
        let linked = self.session.is_some();
        let busy = self.job.is_some();
        row()
            .gap_2()
            .items_center()
            .child(
                div().flex_1().child(
                    Input::new(&self.profile)
                        .small()
                        .disabled(busy)
                        .aria_label(tr("Connection name")),
                ),
            )
            .child(
                btn("mcp-load", tr("Load profile"), "Load profile")
                    .disabled(linked || busy)
                    .on_click(cx.listener(|v, _, w, cx| v.mcp_profile(false, w, cx))),
            )
            .child(
                btn("mcp-save", tr("Save profile"), "Save profile")
                    .disabled(busy)
                    .on_click(cx.listener(|v, _, w, cx| v.mcp_profile(true, w, cx))),
            )
            .child(
                btn("mcp-scripts", tr("Scripts"), "Scripts")
                    .selected(self.scripts.active.is_some() || self.scripts.enabled)
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(m) = &mut v.mcp {
                            m.scripts.active = if m.scripts.active.is_some() {
                                None
                            } else {
                                Some(if m.session.is_some() { 2 } else { 0 })
                            };
                            cx.notify();
                        }
                    })),
            )
            .when(!linked && !self.local, |s| {
                s.child(
                    btn("mcp-oauth", tr("Connect with OAuth"), "Connect with OAuth")
                        .disabled(busy)
                        .on_click(cx.listener(|v, _, w, cx| v.mcp_oauth(w, cx))),
                )
            })
            .when(linked, |s| {
                s.child(
                    btn("mcp-activity", tr("Activity"), "Activity").on_click(cx.listener(
                        |v, _, w, cx| {
                            if let Some(m) = &mut v.mcp
                                && let Some(s) = &m.session
                            {
                                m.scripts.active = None;
                                m.reply = code(s.activity(), false, w, cx);
                                cx.notify();
                            }
                        },
                    )),
                )
            })
    }
}

impl InsomniaAppView {
    fn mcp_profile(&mut self, save: bool, w: &mut Window, cx: &mut Cx) {
        let key = format!(
            "mcp-profile-v1/{}/{}",
            self.ws().id,
            self.environment().map(|e| e.id).unwrap_or_default()
        );
        let Some(m) = &mut self.mcp else {
            return;
        };
        if m.job.is_some() || !save && m.session.is_some() {
            return;
        }
        let name = read(&m.profile, cx).trim().to_owned();
        let result = (|| -> Result<(), &'static str> {
            if name.is_empty() || name.len() > 96 || name.chars().any(char::is_control) {
                return Err("Enter a connection name");
            }
            let mut profiles: std::collections::BTreeMap<String, Profile> = match self
                .services
                .read_local(&key)
                .map_err(|_| "Cannot read profiles")?
            {
                Some(raw) => serde_json::from_str(&raw).map_err(|_| "Cannot read profiles")?,
                None => Default::default(),
            };
            if save {
                let profile = if m.local {
                    let program = read(&m.executable, cx);
                    let args = read(&m.parameters, cx);
                    Launch::new(&program, &args)?;
                    Profile::Stdio { program, args }
                } else {
                    Profile::Http {
                        address: read(&m.address, cx),
                    }
                };
                profiles.insert(name, profile);
                let bytes = serde_json::to_string(&profiles).map_err(|_| "Cannot save profiles")?;
                if bytes.len() > 256 * 1024 || profiles.len() > 64 {
                    return Err("Use up to 64 profiles and 256 KiB");
                }
                self.services
                    .write_local(&key, bytes)
                    .map_err(|_| "Cannot save profiles")?;
            } else {
                m.scripts.enabled = false;
                match profiles.remove(&name).ok_or("Unknown connection name")? {
                    Profile::Http { address } => {
                        m.local = false;
                        m.address = field(&address, "https://example.com/mcp", false, w, cx);
                    }
                    Profile::Stdio { program, args } => {
                        m.local = true;
                        m.executable = field(&program, tr("Local executable"), false, w, cx);
                        m.parameters = field(&args, "[]", false, w, cx);
                    }
                }
            }
            Ok(())
        })();
        m.message = tr(match result {
            Ok(()) if save => "Saved locally",
            Ok(()) => "Review connection settings",
            Err(e) => e,
        })
        .into();
        cx.notify();
    }

    fn mcp_oauth(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(m) = &self.mcp else {
            return;
        };
        if m.local || m.session.is_some() || m.job.is_some() {
            return;
        }
        let address = read(&m.address, cx);
        let source = self
            .current()
            .and_then(|t| self.desktop.profiles.get(&self.profile_key(t.id)))
            .and_then(|p| p.oauth.map(|grant| (p.origin.clone(), grant)));
        let Some((origin, grant)) = source else {
            self.mcp.as_mut().unwrap().message =
                tr("Sign in on the active HTTP request first").into();
            return cx.notify();
        };
        let limit = Duration::from_secs(self.timeout);
        let services = self.services.clone();
        self.mcp_job(w, cx, Phase::Connect, move |conn| async move {
            conn.unwrap_or(insomnia_mcp::Connection::new(&address)?)
                .connect_oauth(limit, &origin, move || {
                    let services = services.clone();
                    async move {
                        services
                            .mcp_access(grant)
                            .await
                            .map_err(|_| "Sign in again")
                    }
                })
                .await
                .map(Data::Connected)
        });
    }
}
#[test]
fn stdio_settings_do_not_contain_launch_permission_or_login() {
    let p = Profile::Stdio {
        program: "example".into(),
        args: "[]".into(),
    };
    assert_eq!(
        serde_json::to_value(&p).unwrap(),
        serde_json::json!({"Stdio":{"program":"example","args":"[]"}})
    );
}
