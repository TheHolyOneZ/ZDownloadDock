use std::sync::Arc;

use bytes::Bytes;
use hyper::StatusCode;
use hyper::header::{AUTHORIZATION, HeaderName, HeaderValue};
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::dial::{Dialer, Proxy};
use crate::error::TransferError;
use crate::lanes::Lane;
use crate::request::{Answer, Ask, send};

pub const RELAY_SCHEME: &str = "zddrelay";
pub const RELAY_KEEP: &str = "x-relay-keep";
pub(crate) const FIRST_PIECE: u64 = 1024 * 1024;
const LONGEST_ANSWER: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayLine {
    pub host: String,
    pub port: u16,
    pub token: String,
    pub print: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayWish {
    pub link: String,
    pub headers: Vec<(String, String)>,
    pub from: u64,
    pub validator: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RelayOpened {
    pub id: String,
    pub link: String,
    pub name: String,
    pub total: u64,
    pub etag: Option<String>,
    pub modified: Option<String>,
    pub window: u64,
    pub status: Option<u16>,
    pub problem: Option<String>,
}

impl RelayLine {
    pub fn parse(text: &str) -> Option<Self> {
        let link = Url::parse(text.trim()).ok().filter(|link| link.scheme() == RELAY_SCHEME)?;
        let part = |name: &str| link.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
        let host = link.host_str().filter(|host| !host.is_empty())?.to_owned();
        let (token, print) = (part("token")?, part("cert")?.to_ascii_lowercase());
        let plain = |text: &str| text.bytes().all(|byte| byte.is_ascii_alphanumeric());
        let fits = plain(&token) && token.len() >= 32 && plain(&print) && print.len() == 64;
        fits.then(|| Some(Self { host, port: link.port()?, token, print }))?
    }

    pub fn text(&self) -> String {
        format!("{RELAY_SCHEME}://{}:{}?token={}&cert={}", self.host, self.port, self.token, self.print)
    }
}

pub fn print_of(certificate: &[u8]) -> String {
    Sha256::digest(certificate).iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Debug)]
struct Pinned {
    print: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if print_of(end_entity) == self.print {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Clone)]
pub struct Relay {
    base: Url,
    headers: Vec<(HeaderName, HeaderValue)>,
    dialer: Dialer,
    pub always: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Relayed {
    pub(crate) link: Url,
    pub(crate) span: u64,
}

fn down(error: impl std::fmt::Display) -> TransferError {
    TransferError::Relay(error.to_string())
}

impl Relay {
    pub fn new(line: &RelayLine, proxy: Proxy, always: bool) -> Result<Self, TransferError> {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let verifier = Arc::new(Pinned { print: line.print.clone(), provider: Arc::clone(&provider) });
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(down)?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        let base = Url::parse(&format!("https://{}:{}/v1/", line.host, line.port)).map_err(down)?;
        let value = HeaderValue::from_str(&format!("Bearer {}", line.token)).map_err(down)?;
        Ok(Self { base, headers: vec![(AUTHORIZATION, value)], dialer: Dialer::with_tls(config, proxy), always })
    }

    async fn ask<'a>(
        &'a self,
        lane: &Arc<Lane>,
        link: &'a Url,
        headers: &'a [(HeaderName, HeaderValue)],
        range: Option<(u64, u64)>,
        message: Option<&'a Bytes>,
    ) -> Result<Answer, TransferError> {
        let range = range.map(|(start, end)| (start, Some(end)));
        let ask = Ask { url: link, home: link, headers, login: None, range, validator: None, message };
        send(&self.dialer.via(lane), &ask).await
    }

    pub async fn hello(&self, lane: &Arc<Lane>) -> Result<String, TransferError> {
        let link = self.base.join("hello").map_err(down)?;
        let mut answer = self.ask(lane, &link, &self.headers, None, None).await.map_err(down)?;
        match answer.status.as_u16() {
            200 => Ok(String::from_utf8_lossy(&read(&mut answer).await?).into_owned()),
            401 => Err(down("it does not accept the token")),
            status => Err(down(format!("it answered {status}"))),
        }
    }

    pub(crate) async fn open(
        &self,
        lane: &Arc<Lane>,
        wish: &RelayWish,
    ) -> Result<(RelayOpened, Relayed), TransferError> {
        let link = self.base.join("open").map_err(down)?;
        let message = Bytes::from(serde_json::to_vec(wish).map_err(down)?);
        let mut answer = self.ask(lane, &link, &self.headers, None, Some(&message)).await.map_err(down)?;
        if answer.status != StatusCode::OK {
            return Err(down(match answer.status.as_u16() {
                401 => "it does not accept the token".to_owned(),
                503 => "it is busy".to_owned(),
                status => format!("it answered {status}"),
            }));
        }
        let opened: RelayOpened = serde_json::from_slice(&read(&mut answer).await?).map_err(down)?;
        match opened.status {
            Some(status @ (429 | 503)) => return Err(TransferError::Busy { seconds: None, status }),
            Some(status) => return Err(TransferError::Status(status)),
            None => {}
        }
        if let Some(problem) = &opened.problem {
            return Err(down(problem));
        }
        if opened.total == 0 || opened.window < 8 * FIRST_PIECE {
            return Err(down("it cannot combine this file"));
        }
        let link = self.base.join(&format!("data/{}", opened.id)).map_err(down)?;
        let span = opened.window / 2;
        Ok((opened, Relayed { link, span }))
    }

    pub(crate) async fn piece(
        &self,
        lane: &Arc<Lane>,
        relayed: &Relayed,
        (start, end): (u64, u64),
        keep: u64,
    ) -> Result<Answer, TransferError> {
        let mut headers = self.headers.clone();
        headers.push((HeaderName::from_static(RELAY_KEEP), HeaderValue::from(keep)));
        let answer = self.ask(lane, &relayed.link, &headers, Some((start, end)), None).await?;
        match answer.status {
            StatusCode::PARTIAL_CONTENT => Ok(answer),
            StatusCode::NOT_FOUND | StatusCode::GONE => {
                Err(TransferError::Network("the relay no longer has this part".into()))
            }
            _ => Err(answer.problem()),
        }
    }

    pub(crate) async fn done(&self, lane: &Arc<Lane>, relayed: &Relayed) {
        let link = Url::parse(&format!("{}/done", relayed.link));
        if let Ok(link) = link {
            let _ = self.ask(lane, &link, &self.headers, None, Some(&Bytes::new())).await;
        }
    }
}

async fn read(answer: &mut Answer) -> Result<Vec<u8>, TransferError> {
    let mut body = Vec::new();
    while let Some(data) = answer.chunk().await.map_err(down)? {
        if body.len() + data.len() > LONGEST_ANSWER {
            return Err(down("its answer is too long"));
        }
        body.extend_from_slice(&data);
    }
    Ok(body)
}
