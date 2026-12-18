#[path = "kafka_msk.rs"]
mod msk;
#[path = "kafka_oauth.rs"]
mod oauth;

use super::{Result, TRANSPORT};
use rskafka::client::{
    ClientBuilder, Credentials, OauthBearerCredentials, OauthCallback, SaslConfig,
};
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::sync::Arc;

const BAD_TLS: &str = "Invalid Kafka certificate, key or trust store";
const BAD_AUTH: &str = "Missing or invalid Kafka credentials";
const MECHANISMS: &str =
    "Use plain, scram-sha-256, scram-sha-512, oauthbearer, oauth2, oauth2-refresh or aws-msk-iam";

#[derive(Default)]
pub(super) struct Settings {
    pub mechanism: Option<String>,
    pub ca: Option<String>,
    pub cert: Option<String>,
    pub key: Option<String>,
}

#[derive(Default)]
pub(super) struct Security {
    tls: Option<Arc<ClientConfig>>,
    sasl: Option<SaslConfig>,
}

fn pem(path: &str) -> Result<Vec<u8>> {
    super::super::read(path, 1024 * 1024).map_err(|_| BAD_TLS)
}

fn certs(path: &str) -> Result<Vec<CertificateDer<'static>>> {
    let bytes = pem(path)?;
    let certs = CertificateDer::pem_slice_iter(&bytes)
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| BAD_TLS)?;
    if certs.is_empty() {
        return Err(BAD_TLS);
    }
    Ok(certs)
}

fn bearer(callback: OauthCallback) -> SaslConfig {
    SaslConfig::Oauthbearer(OauthBearerCredentials {
        callback,
        authz_id: None,
        bearer_kvs: Vec::new(),
    })
}

fn credential(name: &str) -> Result<String> {
    std::env::var(name)
        .ok()
        .filter(|s| !s.is_empty() && s.len() <= 16 * 1024 && !s.chars().any(char::is_control))
        .ok_or(BAD_AUTH)
}

fn sasl(mechanism: &str) -> Result<SaslConfig> {
    let login = || -> Result<Credentials> {
        Ok(Credentials::new(
            credential("RUSTSOMNIA_KAFKA_USERNAME")?,
            credential("RUSTSOMNIA_KAFKA_PASSWORD")?,
        ))
    };
    Ok(match mechanism.to_ascii_lowercase().as_str() {
        "plain" => SaslConfig::Plain(login()?),
        "scram-sha-256" => SaslConfig::ScramSha256(login()?),
        "scram-sha-512" => SaslConfig::ScramSha512(login()?),
        "oauthbearer" => {
            let token = credential("RUSTSOMNIA_KAFKA_TOKEN")?;
            if !oauth::valid_token(&token) {
                return Err(BAD_AUTH);
            }
            bearer(Arc::new(move || {
                Box::pin(std::future::ready(Ok(token.clone())))
            }))
        }
        "oauth2" => oauth::mechanism(false)?,
        "oauth2-refresh" => oauth::mechanism(true)?,
        "aws-msk-iam" => msk::mechanism()?,
        _ => return Err(MECHANISMS),
    })
}

impl Settings {
    pub fn configure(self, tls: bool) -> Result<Security> {
        if !tls {
            if self.mechanism.is_some()
                || self.ca.is_some()
                || self.cert.is_some()
                || self.key.is_some()
            {
                return Err("Kafka authentication and certificates require kafkas://");
            }
            return Ok(Security::default());
        }
        if self.cert.is_some() != self.key.is_some() {
            return Err("Provide --kafka-cert and --kafka-key together");
        }
        let sasl = self.mechanism.as_deref().map(sasl).transpose()?;
        let mut roots = RootCertStore::empty();
        if let Some(path) = self.ca {
            for cert in certs(&path)? {
                roots.add(cert).map_err(|_| BAD_TLS)?;
            }
        } else {
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        }
        if roots.is_empty() {
            return Err(BAD_TLS);
        }
        let builder = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| TRANSPORT)?
        .with_root_certificates(roots);
        let config = match (self.cert, self.key) {
            (Some(cert), Some(key)) => {
                let key = PrivateKeyDer::from_pem_slice(&pem(&key)?).map_err(|_| BAD_TLS)?;
                builder
                    .with_client_auth_cert(certs(&cert)?, key)
                    .map_err(|_| BAD_TLS)?
            }
            _ => builder.with_no_client_auth(),
        };
        Ok(Security {
            tls: Some(Arc::new(config)),
            sasl,
        })
    }
}

impl Security {
    pub fn apply(&self, mut builder: ClientBuilder) -> ClientBuilder {
        if let Some(tls) = &self.tls {
            builder = builder.tls_config(tls.clone());
        }
        if let Some(auth) = &self.sasl {
            builder = builder.sasl_config(auth.clone());
        }
        builder
    }
}
