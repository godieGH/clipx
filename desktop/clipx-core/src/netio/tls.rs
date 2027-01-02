//! TLS 1.3 mutual authentication under the WebSocket transport.
//!
//! There is no CA. Each device wraps its existing Ed25519 identity key in a
//! self-signed X.509 certificate, so the certificate is only a container that
//! carries the public key through the handshake. The handshake proves the peer
//! owns that key; *who* the key belongs to is decided afterwards by the caller
//! (device id == sha256(key), then the trusted-device pin).

use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig, SignatureScheme,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::device::identity::DeviceIdentity;

/// Object-safe stream the WebSocket layer runs on, so plaintext (legacy peers)
/// and TLS connections share one `run_connection`.
pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
pub type PeerIo = Box<dyn Io>;

/// First byte of a TLS record carrying a handshake (ClientHello). A plaintext
/// WebSocket client starts with the ASCII `G` of `GET`, so one peeked byte
/// tells the two apart on a single port.
pub const TLS_HANDSHAKE_BYTE: u8 = 0x16;

/// Fixed SNI/name. It is never validated (trust comes from the pinned key).
const TLS_SERVER_NAME: &str = "clipx";

/// Accepts any certificate that carries a valid Ed25519 signature over the
/// handshake. Trust is *not* decided here; the caller pins the key afterwards.
#[derive(Debug)]
struct AcceptAnyEd25519(Arc<CryptoProvider>);

impl ServerCertVerifier for AcceptAnyEd25519 {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

impl ClientCertVerifier for AcceptAnyEd25519 {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

/// ring-backed provider. rustls deprecated this constructor only because the
/// ring backend lacks post-quantum key exchange; ring is kept deliberately since it
/// builds cleanly for the Android target, and the traffic is short-lived LAN sync.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Extracts the raw Ed25519 public key from a certificate's SPKI.
pub fn ed25519_key_from_cert(der: &[u8]) -> Option<[u8; 32]> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    let spki = cert.public_key();
    if spki.algorithm.algorithm != x509_parser::oid_registry::OID_SIG_ED25519 {
        return None;
    }
    <[u8; 32]>::try_from(spki.subject_public_key.data.as_ref()).ok()
}

fn peer_key_of(certs: Option<&[CertificateDer<'static>]>) -> Result<[u8; 32]> {
    let cert = certs
        .and_then(|c| c.first())
        .ok_or_else(|| anyhow!("peer sent no certificate"))?;
    ed25519_key_from_cert(cert).ok_or_else(|| anyhow!("peer certificate is not an Ed25519 key"))
}

/// TLS acceptor + connector built once from this device's identity.
pub struct TlsContext {
    acceptor: TlsAcceptor,
    connector: TlsConnector,
}

impl TlsContext {
    pub fn new(identity: &DeviceIdentity) -> Result<Self> {
        let provider = provider();
        let verifier = Arc::new(AcceptAnyEd25519(provider.clone()));

        let key_der = PrivatePkcs8KeyDer::from(identity.tls_pkcs8_der());
        let key_pair = rcgen::KeyPair::from_pkcs8_der_and_sign_algo(&key_der, &rcgen::PKCS_ED25519)
            .context("identity key rejected by rcgen")?;
        let cert = rcgen::CertificateParams::new(vec![TLS_SERVER_NAME.to_string()])?
            .self_signed(&key_pair)
            .context("self-signing device certificate failed")?;
        let chain = vec![cert.der().clone()];
        let private_key = PrivateKeyDer::Pkcs8(key_der);

        let server = ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_client_cert_verifier(verifier.clone())
            .with_single_cert(chain.clone(), private_key.clone_key())?;

        let client = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_auth_cert(chain, private_key)?;

        Ok(Self {
            acceptor: TlsAcceptor::from(Arc::new(server)),
            connector: TlsConnector::from(Arc::new(client)),
        })
    }

    /// Server side. Returns the stream and the peer's Ed25519 public key.
    pub async fn accept(&self, tcp: TcpStream) -> Result<(PeerIo, [u8; 32])> {
        let tls = self
            .acceptor
            .accept(tcp)
            .await
            .inspect_err(|error| tracing::warn!(%error, "incoming TLS handshake failed"))?;
        let key = peer_key_of(tls.get_ref().1.peer_certificates())
            .inspect_err(|error| tracing::warn!(%error, "incoming peer certificate rejected"))?;
        tracing::debug!("incoming TLS handshake complete");
        Ok((Box::new(tls), key))
    }

    /// Client side. Returns the stream and the peer's Ed25519 public key.
    pub async fn connect(&self, tcp: TcpStream) -> Result<(PeerIo, [u8; 32])> {
        let name = ServerName::try_from(TLS_SERVER_NAME)?;
        let tls = self
            .connector
            .connect(name, tcp)
            .await
            .inspect_err(|error| tracing::warn!(%error, "outgoing TLS handshake failed"))?;
        let key = peer_key_of(tls.get_ref().1.peer_certificates())
            .inspect_err(|error| tracing::warn!(%error, "outgoing peer certificate rejected"))?;
        tracing::debug!("outgoing TLS handshake complete");
        Ok((Box::new(tls), key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn identity(tag: &str) -> DeviceIdentity {
        let path = std::env::temp_dir().join(format!("clipx-tls-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        DeviceIdentity::load_or_create(path).unwrap()
    }

    #[tokio::test]
    async fn mutual_handshake_exposes_each_peers_identity_key() {
        let (a, b) = (identity("a"), identity("b"));
        let (ctx_a, ctx_b) = (TlsContext::new(&a).unwrap(), TlsContext::new(&b).unwrap());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let (mut io, peer) = ctx_b.accept(tcp).await.unwrap();
            let mut buf = [0u8; 4];
            io.read_exact(&mut buf).await.unwrap();
            io.write_all(&buf).await.unwrap();
            io.flush().await.unwrap();
            (peer, buf)
        });

        let tcp = TcpStream::connect(addr).await.unwrap();
        let (mut io, server_key) = ctx_a.connect(tcp).await.unwrap();
        io.write_all(b"ping").await.unwrap();
        io.flush().await.unwrap();
        let mut echo = [0u8; 4];
        io.read_exact(&mut echo).await.unwrap();

        let (client_key_seen_by_server, got) = server.await.unwrap();
        assert_eq!(&echo, b"ping");
        assert_eq!(&got, b"ping");
        assert_eq!(
            server_key,
            b.public_key_bytes(),
            "client sees server's identity key"
        );
        assert_eq!(
            client_key_seen_by_server,
            a.public_key_bytes(),
            "server sees client's identity key"
        );
    }

    #[tokio::test]
    async fn client_without_certificate_is_rejected() {
        let b = identity("c");
        let ctx_b = TlsContext::new(&b).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            ctx_b.accept(tcp).await.is_err()
        });

        // Plain rustls client with no client certificate.
        let provider = provider();
        let cfg = ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyEd25519(provider)))
            .with_no_client_auth();
        let tcp = TcpStream::connect(addr).await.unwrap();
        let _ = TlsConnector::from(Arc::new(cfg))
            .connect(ServerName::try_from("clipx").unwrap(), tcp)
            .await;
        assert!(
            server.await.unwrap(),
            "server must refuse a cert-less client"
        );
    }
}
