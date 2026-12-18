use super::{BAD_AUTH, Result, SaslConfig, bearer, credential};
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{SignableBody, SignableRequest, SignatureLocation, SigningSettings, sign},
    sign::v4,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

pub(super) fn mechanism() -> Result<SaslConfig> {
    let region = credential("RUSTSOMNIA_KAFKA_AWS_REGION")?;
    let session = "RUSTSOMNIA_KAFKA_AWS_SESSION_TOKEN";
    let credentials = Credentials::new(
        credential("RUSTSOMNIA_KAFKA_AWS_ACCESS_KEY_ID")?,
        credential("RUSTSOMNIA_KAFKA_AWS_SECRET_ACCESS_KEY")?,
        std::env::var_os(session)
            .map(|_| credential(session))
            .transpose()?,
        None,
        "explicit",
    );
    token(&region, &credentials, SystemTime::now())?;
    Ok(bearer(Arc::new(move || {
        let signed = token(&region, &credentials, SystemTime::now()).map_err(Into::into);
        Box::pin(std::future::ready(signed))
    })))
}

fn token(region: &str, credentials: &Credentials, now: SystemTime) -> Result<String> {
    if region.is_empty()
        || region.len() > 63
        || !region
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err(BAD_AUTH);
    }
    let suffix = if region.starts_with("cn-") {
        "amazonaws.com.cn"
    } else {
        "amazonaws.com"
    };
    let mut url = reqwest::Url::parse(&format!(
        "https://kafka.{region}.{suffix}/?Action=kafka-cluster%3AConnect"
    ))
    .map_err(|_| BAD_AUTH)?;
    let identity = credentials.clone().into();
    let mut settings = SigningSettings::default();
    settings.expires_in = Some(Duration::from_secs(900));
    settings.signature_location = SignatureLocation::QueryParams;
    let params = v4::SigningParams::builder()
        .identity(&identity)
        .region(region)
        .name("kafka-cluster")
        .time(now)
        .settings(settings)
        .build()
        .map_err(|_| BAD_AUTH)?
        .into();
    let request = SignableRequest::new(
        "GET",
        url.as_str(),
        std::iter::empty(),
        SignableBody::Bytes(b""),
    )
    .map_err(|_| BAD_AUTH)?;
    let (signed, _) = sign(request, &params).map_err(|_| BAD_AUTH)?.into_parts();
    // MSK expects an unsigned User-Agent after the SigV4 query fields.
    for (name, value) in signed.params() {
        url.query_pairs_mut().append_pair(name, value);
    }
    url.query_pairs_mut()
        .append_pair("User-Agent", "RustSomnia");
    Ok(B64.encode(url.as_str()))
}

#[test]
fn signs_msk_connect_with_temporary_credentials() {
    let creds = Credentials::new(
        "example",
        "fixture",
        Some("test+/=".into()),
        None,
        "fixture",
    );
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1704067200);
    assert!(token("host.invalid", &creds, now).is_err());
    let signed = token("us-east-1", &creds, now).unwrap();
    assert!(!signed.contains('='));
    let bytes = B64.decode(signed).unwrap();
    let url = reqwest::Url::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("kafka.us-east-1.amazonaws.com"));
    let fields = url
        .query_pairs()
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(fields["Action"], "kafka-cluster:Connect");
    assert_eq!(fields["X-Amz-Expires"], "900");
    assert_eq!(fields["X-Amz-Security-Token"], "test+/=");
    assert_eq!(
        fields["X-Amz-Signature"],
        "ade2b2de0edfcc52169cb32f6febf437da83b7321f4e79de9437b7e672e3237f"
    );
    assert_eq!(fields["User-Agent"], "RustSomnia");
}
