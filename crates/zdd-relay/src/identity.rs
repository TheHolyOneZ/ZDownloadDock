use std::fmt::Write;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

const CERTIFICATE: &str = "relay.crt";
const KEY: &str = "relay.key";
const TOKEN: &str = "relay.token";

pub(crate) struct Identity {
    pub(crate) certificate: CertificateDer<'static>,
    pub(crate) key: PrivateKeyDer<'static>,
    pub(crate) token: String,
}

fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

fn random_token() -> io::Result<String> {
    let mut data = [0; 24];
    getrandom::fill(&mut data).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(data.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    }))
}

impl Identity {
    pub(crate) fn load(folder: &Path, renew: bool) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let (certificate, key, token) = (folder.join(CERTIFICATE), folder.join(KEY), folder.join(TOKEN));
        if renew || !(certificate.is_file() && key.is_file() && token.is_file()) {
            let made = rcgen::generate_simple_self_signed(vec!["zdownloaddock-relay".to_owned()]);
            let made = made.map_err(|error| io::Error::other(error.to_string()))?;
            write_private(&key, &made.signing_key.serialize_der())?;
            write_private(&certificate, made.cert.der())?;
            write_private(&token, random_token()?.as_bytes())?;
        }
        Ok(Self {
            certificate: CertificateDer::from(fs::read(certificate)?),
            key: PrivateKeyDer::from(PrivatePkcs8KeyDer::from(fs::read(key)?)),
            token: fs::read_to_string(token)?.trim().to_owned(),
        })
    }
}
