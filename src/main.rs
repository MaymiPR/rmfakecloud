//! rmfakecloud: a self-hosted cloud for the reMarkable tablet (Rust rewrite of ddvk/rmfakecloud).

mod api;
mod auth;
mod cli;
mod config;
mod db;
mod email;
mod events;
mod hub;
mod hwr;
mod integrations;
mod link;
mod product;
mod logging;
mod mqtt;
mod notes;
mod obsidian;
mod pages;
mod mods;
mod paprika;
#[cfg(test)]
mod real_services;
mod s3;
mod smb;
mod search;
mod state;
mod storage;
mod tablet;
mod updates;
mod user;
#[cfg(test)]
mod props;
mod util;

use anyhow::{Context, Result};
use std::net::SocketAddr;
use std::sync::Arc;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn usage() {
    println!("Version: {VERSION}");
    println!("{}", cli::USAGE);
    println!("{}", config::env_vars_help());
}

#[allow(deprecated)]
fn load_tls(cert: &std::path::Path, key: &std::path::Path) -> Result<Arc<rustls::ServerConfig>> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert).context("unable to load certificate")?.collect::<Result<_, _>>().context("unable to load certificate")?;
    let key = PrivateKeyDer::from_pem_file(key).context("unable to load certificate key")?;
    let mut cfg = rustls::ServerConfig::builder().with_no_client_auth().with_single_cert(certs, key).context("unable to load certificate")?;
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("Stopping the service...");
}

async fn run(cfg: Arc<config::Config>) -> Result<()> {
    cfg.verify();
    tracing::info!("Version: {VERSION}");
    if cfg.cloud_host != config::DEFAULT_HOST {
        tracing::info!("STORAGE_URL (Cloud URL): {}", cfg.storage_url);
        tracing::info!("(Cloud HOST): {}", cfg.cloud_host);
    }
    tracing::info!("Data: {}", cfg.data_dir.display());
    pages::init_templates(&cfg.data_dir);
    let count = pages::templates().list().len();
    tracing::info!("Page templates: {} ({count} files)", pages::templates_dir().display());
    pages::init_fonts(&cfg.data_dir);
    tracing::info!("Fonts: {} ({} faces)", pages::fonts_dir().display(), pages::fonts().found().len());

    let tls = match (&cfg.tls_cert, &cfg.tls_key) {
        (Some(c), Some(k)) => Some(load_tls(c, k)?),
        _ => None,
    };
    let app = api::App::new(cfg.clone())?;
    api::sweep_temp_files(&app.st);
    search::start(app.st.clone(), app.db.clone(), cfg.clone(), &app.events, app.hub.clone());
    app.obsidian.start(&app.events);
    app.paprika.start();
    app.mods.start();
    updates::start(cfg.data_dir.clone());

    // mqtt speaks no http, so its TLS config must not offer ALPN
    let mqtt_tls = tls.as_ref().map(|t| {
        let mut m = (**t).clone();
        m.alpn_protocols.clear();
        Arc::new(m)
    });
    let mqtt_address = cfg.mqtt_address(mqtt_tls.is_some());
    if let Some(w) = mqtt::loopback_warning(mqtt_tls.is_some(), mqtt_address) {
        tracing::warn!("{w}");
    }
    if let Err(e) = app.mqtt.clone().listen(mqtt_address, &cfg.mqtt_port, mqtt_tls).await {
        tracing::error!("Failed to start MQTT broker: {e}");
    }

    let port: u16 = cfg.port.parse().with_context(|| format!("invalid PORT {:?}", cfg.port))?;
    let addr = SocketAddr::new(cfg.listen_address, port);
    tracing::info!("HTTP listening on {addr}");
    tracing::info!("{}", if tls.is_some() { "Starting HTTPS server" } else { "Starting HTTP server (plain)" });
    let handle = axum_server::Handle::new();
    let h = handle.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        h.graceful_shutdown(Some(std::time::Duration::from_secs(5)));
    });
    serve(api::router(app), addr, tls, handle, HEADER_READ_TIMEOUT).await.with_context(|| format!("cannot serve on {addr}"))?;
    tracing::info!("Stopped");
    Ok(())
}

/// How long a client has to send a request's headers. A connection that sends them slower is closed; a request's
/// body, a download and a websocket have no limit here.
const HEADER_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Serves the router on `addr`, with TLS when given, until `handle` shuts it down. hyper applies its header read
/// timeout only with a timer, which neither `axum::serve` nor axum-server gives it.
async fn serve(router: axum::Router, addr: SocketAddr, tls: Option<Arc<rustls::ServerConfig>>, handle: axum_server::Handle, header_read: std::time::Duration) -> std::io::Result<()> {
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    match tls {
        Some(tls) => {
            let mut server = axum_server::bind_rustls(addr, axum_server::tls_rustls::RustlsConfig::from_config(tls)).handle(handle);
            server.http_builder().http1().timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(header_read);
            server.serve(service).await
        }
        None => {
            let mut server = axum_server::bind(addr).handle(handle);
            server.http_builder().http1().timer(hyper_util::rt::TokioTimer::new()).header_read_timeout(header_read);
            server.serve(service).await
        }
    }
}

/// `health`: asks the running server on this machine whether it answers (the image's health check: it has no shell
/// or curl). Exit 0 when it does.
fn health() -> i32 {
    use std::io::{Read, Write};
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(3000);
    let listen = std::env::var("LISTEN_ADDRESS").ok().and_then(|a| a.parse::<std::net::IpAddr>().ok()).filter(|a| !a.is_unspecified());
    let addr = std::net::SocketAddr::new(listen.unwrap_or(std::net::Ipv4Addr::LOCALHOST.into()), port);
    let timeout = std::time::Duration::from_secs(5);
    let Ok(mut conn) = std::net::TcpStream::connect_timeout(&addr, timeout) else {
        eprintln!("unhealthy: nothing answers at {addr}");
        return 1;
    };
    // with TLS_CERT the server speaks HTTPS: that it accepts the connection is the answer
    if std::env::var("TLS_CERT").is_ok_and(|c| !c.is_empty()) {
        return 0;
    }
    let _ = conn.set_read_timeout(Some(timeout));
    let mut answer = String::new();
    let asked = conn.write_all(b"GET /health HTTP/1.0\r\nHost: localhost\r\n\r\n").and_then(|()| conn.read_to_string(&mut answer));
    if asked.is_ok() && answer.starts_with("HTTP/1.") && answer.split_whitespace().nth(1) == Some("200") {
        return 0;
    }
    eprintln!("unhealthy: {addr} answered {:?}", answer.lines().next().unwrap_or(""));
    1
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("health") {
        std::process::exit(health());
    }
    if args.iter().skip(1).any(|a| matches!(a.as_str(), "-h" | "--help" | "-help")) {
        usage();
        return;
    }
    logging::init();
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let cfg = match config::Config::from_env() {
        Ok(c) => Arc::new(c),
        Err(e) => {
            tracing::error!("{e:#}");
            std::process::exit(1);
        }
    };
    if args.len() > 1 {
        std::process::exit(cli::handle(&cfg, &args[1..]));
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    if let Err(e) = rt.block_on(run(cfg)) {
        tracing::error!("{e:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

    fn provider() -> Arc<rustls::crypto::CryptoProvider> {
        #[allow(deprecated)]
        Arc::new(rustls::crypto::ring::default_provider())
    }

    /// One DER element: its tag, its length and its content.
    fn der(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        let n = content.len();
        if n < 0x80 {
            out.push(n as u8);
        } else {
            let len: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect();
            out.push(0x80 | len.len() as u8);
            out.extend(len);
        }
        out.extend_from_slice(content);
        out
    }

    /// A throwaway self-signed Ed25519 certificate for localhost, made here: no key is kept in the repository.
    fn self_signed() -> Arc<rustls::ServerConfig> {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let ed25519 = der(0x30, &der(0x06, &[0x2b, 0x65, 0x70]));
        let name = der(0x30, &der(0x31, &der(0x30, &[der(0x06, &[0x55, 0x04, 0x03]), der(0x0c, b"localhost")].concat())));
        let validity = der(0x30, &[der(0x17, b"200101000000Z"), der(0x18, b"99991231235959Z")].concat());
        let spki = der(0x30, &[ed25519.clone(), der(0x03, &[&[0u8][..], key.public_key().as_ref()].concat())].concat());
        let tbs = der(0x30, &[der(0xa0, &der(0x02, &[2])), der(0x02, &[1]), ed25519.clone(), name.clone(), validity, name, spki].concat());
        let sig = key.sign(&tbs);
        let cert = der(0x30, &[tbs, ed25519, der(0x03, &[&[0u8][..], sig.as_ref()].concat())].concat());
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(pkcs8.as_ref().to_vec().into());
        let cfg = rustls::ServerConfig::builder_with_provider(provider()).with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(vec![cert.into()], key).unwrap();
        Arc::new(cfg)
    }

    /// The test's client takes the throwaway certificate as it is.
    #[derive(Debug)]
    struct AnyCert;
    impl rustls::client::danger::ServerCertVerifier for AnyCert {
        fn verify_server_cert(&self, _: &rustls::pki_types::CertificateDer, _: &[rustls::pki_types::CertificateDer], _: &rustls::pki_types::ServerName, _: &[u8], _: rustls::pki_types::UnixTime) -> std::result::Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &rustls::pki_types::CertificateDer, _: &rustls::DigitallySignedStruct) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(&self, _: &[u8], _: &rustls::pki_types::CertificateDer, _: &rustls::DigitallySignedStruct) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            provider().signature_verification_algorithms.supported_schemes()
        }
    }

    /// Starts `serve` on a free port with a one-second header timeout.
    async fn start(tls: Option<Arc<rustls::ServerConfig>>) -> (SocketAddr, axum_server::Handle) {
        let router = axum::Router::new().route("/", axum::routing::get(|| async { "hello" }));
        let handle = axum_server::Handle::new();
        let h = handle.clone();
        tokio::spawn(async move { serve(router, "127.0.0.1:0".parse().unwrap(), tls, h, Duration::from_secs(1)).await.unwrap() });
        let addr = handle.listening().await.expect("the server listens");
        (addr, handle)
    }

    /// A whole request is answered; one whose headers stop halfway is closed after the timeout.
    async fn answers_and_closes<S: AsyncRead + AsyncWrite + Unpin>(mut whole: S, mut half: S) {
        whole.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await.unwrap();
        let mut answer = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), whole.read_to_end(&mut answer)).await.expect("an answer");
        let answer = String::from_utf8_lossy(&answer);
        assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("hello"), "{answer}");

        half.write_all(b"GET / HTTP/1.1\r\nHost: local").await.unwrap();
        half.flush().await.unwrap();
        let started = Instant::now();
        let mut rest = Vec::new();
        let closed = tokio::time::timeout(Duration::from_secs(10), half.read_to_end(&mut rest)).await;
        assert!(closed.is_ok(), "the half-sent request is still open after 10 s");
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(900) && took < Duration::from_secs(5), "closed after {took:?}");
        assert!(!String::from_utf8_lossy(&rest).contains("200 OK"));
    }

    #[tokio::test]
    async fn a_half_sent_request_is_closed_on_plain_http() {
        let (addr, handle) = start(None).await;
        let connect = || tokio::net::TcpStream::connect(addr);
        answers_and_closes(connect().await.unwrap(), connect().await.unwrap()).await;
        handle.shutdown();
    }

    #[tokio::test]
    async fn a_half_sent_request_is_closed_on_https() {
        let (addr, handle) = start(Some(self_signed())).await;
        let mut client = rustls::ClientConfig::builder_with_provider(provider()).with_safe_default_protocol_versions().unwrap().dangerous().with_custom_certificate_verifier(Arc::new(AnyCert)).with_no_client_auth();
        client.alpn_protocols = vec![b"http/1.1".to_vec()];
        let connector = tokio_rustls::TlsConnector::from(Arc::new(client));
        let connect = || async {
            let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
            connector.connect(rustls::pki_types::ServerName::try_from("localhost").unwrap(), tcp).await.unwrap()
        };
        answers_and_closes(connect().await, connect().await).await;
        handle.shutdown();
    }
}
