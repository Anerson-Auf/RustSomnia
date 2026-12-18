use super::Result;
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{
        PayloadChecksumKind, PercentEncodingMode, SignableBody, SignableRequest, SigningSettings,
        UriPathNormalizationMode,
    },
    sign::v4,
};
use reqwest::{
    Request,
    header::{HeaderName, HeaderValue},
};
use std::time::SystemTime;

pub(super) fn sign(request: &mut Request, fields: &[String], now: SystemTime) -> Result<()> {
    let error = "Cannot sign AWS request";
    if !fields[2..4]
        .iter()
        .all(|s| s.len() <= 63 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
    {
        return Err("Check AWS region and service");
    }
    if !fields[0].is_ascii() || !fields[4].is_ascii() {
        return Err(error);
    }
    let identity = Credentials::new(
        fields[0].clone(),
        fields[1].clone(),
        (!fields[4].is_empty()).then(|| fields[4].clone()),
        None,
        "explicit",
    )
    .into();
    let mut settings = SigningSettings::default();
    if fields[3] == "s3" {
        // Repeated slashes and escaped octets are part of the object key.
        settings.percent_encoding_mode = PercentEncodingMode::Single;
        settings.uri_path_normalization_mode = UriPathNormalizationMode::Disabled;
        settings.payload_checksum_kind = PayloadChecksumKind::XAmzSha256;
    }
    let params = v4::SigningParams::builder()
        .identity(&identity)
        .region(&fields[2])
        .name(&fields[3])
        .time(now)
        .settings(settings)
        .build()
        .map_err(|_| error)?
        .into();
    let headers = request
        .headers()
        .iter()
        .map(|(k, v)| Ok((k.as_str(), v.to_str().map_err(|_| error)?)))
        .collect::<Result<Vec<_>>>()?;
    let payload = match request.body() {
        Some(body) => body.as_bytes().ok_or(error)?,
        None => &[],
    };
    let signable = SignableRequest::new(
        request.method().as_str(),
        request.url().as_str(),
        headers.into_iter(),
        SignableBody::Bytes(payload),
    )
    .map_err(|_| error)?;
    let (instructions, _) = aws_sigv4::http_request::sign(signable, &params)
        .map_err(|_| error)?
        .into_parts();
    for (name, value) in instructions.headers() {
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| error)?;
        let mut value = HeaderValue::from_str(value).map_err(|_| error)?;
        value.set_sensitive(true);
        request.headers_mut().insert(name, value);
    }
    Ok(())
}

#[test]
fn s3_signs_the_exact_key_payload_and_session_token() {
    use std::time::Duration;
    let mut request = reqwest::Client::new()
        .put("https://bucket.example.org/a//b%20file?z=2&a=1")
        .body("example")
        .build()
        .unwrap();
    let fields = ["example", "synthetic", "us-east-1", "s3", "temporary"].map(String::from);
    sign(
        &mut request,
        &fields,
        SystemTime::UNIX_EPOCH + Duration::from_secs(1735689600),
    )
    .unwrap();
    let headers = request.headers();
    assert_eq!(headers["x-amz-date"], "20250101T000000Z");
    assert!(headers["x-amz-security-token"].is_sensitive());
    assert!(headers["authorization"].is_sensitive());
    assert!(
        headers["authorization"].to_str().unwrap().ends_with(
            "Signature=ca0dd79cb4cda18e9363205204ed0392d9740d872c13d319cd036f4cf0c894a7"
        )
    );
}
