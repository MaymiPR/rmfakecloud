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
    if let Err(e) = app.mqtt.clone().listen(cfg.mqtt_address(mqtt_tls.is_some()), &cfg.mqtt_port, mqtt_tls).await {
        tracing::error!("Failed to start MQTT broker: {e}");
    }

    let router = api::router(app).into_make_service_with_connect_info::<SocketAddr>();
    let port: u16 = cfg.port.parse().with_context(|| format!("invalid PORT {:?}", cfg.port))?;
    let addr = SocketAddr::new(cfg.listen_address, port);
    tracing::info!("HTTP listening on {addr}");
    match tls {
        Some(tls) => {
            tracing::info!("Starting HTTPS server");
            let handle = axum_server::Handle::new();
            let h = handle.clone();
            tokio::spawn(async move {
                shutdown_signal().await;
                h.graceful_shutdown(Some(std::time::Duration::from_secs(5)));
            });
            axum_server::bind_rustls(addr, axum_server::tls_rustls::RustlsConfig::from_config(tls)).handle(handle).serve(router).await?;
        }
        None => {
            tracing::info!("Starting HTTP server (plain)");
            let listener = tokio::net::TcpListener::bind(addr).await.with_context(|| format!("cannot listen on {addr}"))?;
            axum::serve(listener, router).with_graceful_shutdown(shutdown_signal()).await?;
        }
    }
    tracing::info!("Stopped");
    Ok(())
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
