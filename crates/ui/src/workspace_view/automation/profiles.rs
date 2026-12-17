use super::*;
use crate::bridge::Transport;

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) enum Policy {
    #[default]
    Inherit,
    Own,
    Off,
}

fn connection(
    policy: Policy,
    mut own: Option<Transport>,
    shared: Option<&Transport>,
    explicit: bool,
) -> Result<Option<Transport>, &'static str> {
    if policy == Policy::Off {
        if let Some(p) = &mut own {
            p.oauth = None;
            if p.ca.is_empty() && p.identity.is_empty() && p.proxy.is_empty() {
                return Ok(None);
            }
        }
    } else if policy == Policy::Inherit
        && !explicit
        && own.as_ref().is_none_or(|p| p.oauth.is_none())
        && let Some(source) = shared
    {
        let grant = source.oauth.ok_or("Folder login unavailable")?;
        let p = own.get_or_insert_with(|| Transport {
            origin: source.origin.clone(),
            ..Default::default()
        });
        if p.origin != source.origin || p.origin.is_empty() {
            return Err("Folder login belongs to another origin");
        }
        p.oauth = Some(grant);
    }
    Ok(own)
}

impl InsomniaAppView {
    pub(in crate::workspace_view) fn auth_policy(&self, id: Uuid) -> Policy {
        self.desktop
            .auth_modes
            .get(&self.profile_key(id))
            .copied()
            .unwrap_or_default()
    }

    pub(in crate::workspace_view) fn request_profile(
        &self,
        request: &Request,
        folder: Option<Uuid>,
    ) -> Result<Option<Transport>, &'static str> {
        let policy = self.auth_policy(request.id);
        let own = self
            .desktop
            .profiles
            .get(&self.profile_key(request.id))
            .cloned();
        let explicit = request.auth.is_some()
            || request
                .headers
                .entries
                .iter()
                .any(|h| h.enabled && h.name.eq_ignore_ascii_case("authorization"));
        if policy != Policy::Inherit
            || explicit
            || own.as_ref().is_some_and(|p| p.oauth.is_some())
            || self.desktop.shared_logins.is_empty()
        {
            return connection(policy, own, None, explicit);
        }
        let mut ids = Vec::new();
        if let Some(folder) = folder {
            chain(&self.ws().collections, folder, &mut ids);
        }
        let source = ids
            .iter()
            .rev()
            .find_map(|id| self.desktop.shared_logins.get(&self.profile_key(*id)));
        let shared = source
            .map(|id| {
                self.desktop
                    .profiles
                    .get(&self.profile_key(*id))
                    .ok_or("Folder login unavailable")
            })
            .transpose()?;
        connection(policy, own, shared, explicit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_login_can_be_shared_and_only_within_its_origin() {
        let grant = Uuid::new_v4();
        let p = Transport {
            origin: "https://api.example.test".into(),
            proxy: "private".into(),
            identity: "client".into(),
            ca: "private".into(),
            oauth: Some(grant),
        };
        let child = connection(Policy::Inherit, None, Some(&p), false)
            .unwrap()
            .unwrap();
        assert_eq!(child.oauth, p.oauth);
        assert_eq!(child.origin, p.origin);
        assert!(child.proxy.is_empty() && child.ca.is_empty() && child.identity.is_empty());
        assert!(
            connection(Policy::Inherit, None, Some(&p), true)
                .unwrap()
                .is_none()
        );
        assert!(
            connection(Policy::Own, None, Some(&p), false)
                .unwrap()
                .is_none()
        );
        let off = connection(Policy::Off, Some(p.clone()), Some(&p), false)
            .unwrap()
            .unwrap();
        assert!(off.oauth.is_none());
        assert_eq!(off.proxy, p.proxy);
        let other = Transport {
            origin: "https://api.example.test:8443".into(),
            ..Default::default()
        };
        assert!(connection(Policy::Inherit, Some(other), Some(&p), false).is_err());
        assert!(connection(Policy::Inherit, None, Some(&Transport::default()), false).is_err());
    }
}
