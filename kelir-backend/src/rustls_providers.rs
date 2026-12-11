//! **Every rustls client in the binary names its crypto provider** (#835).
//!
//! `rustls` is built with both of its providers since `object_store` 0.14:
//! `ring` for sqlx, lettre and `reqwest` 0.12, `aws_lc_rs` for the `reqwest`
//! 0.13 under `object_store`. With both, rustls cannot pick a process default
//! from its features, and a bare `ClientConfig::builder()` panics. None of the
//! four clients builds one that way today: sqlx names its provider by its own
//! feature, and lettre and both `reqwest`s ask for a process default, which
//! nothing here installs, and then fall back to a named one.
//!
//! **So each of them is built here, in one process**, and a library that
//! starts relying on the default panics in this test rather than on a
//! deployment's first TLS connection. The four sites say so beside the call.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgSslMode};
use sqlx::{ConnectOptions, Connection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

use crate::config::AppConfig;
use crate::mail::Mailer;
use crate::modules::attachment::storage::ObjectStorage;
use crate::modules::integration::domain::endpoint::HttpMethod;
use crate::modules::integration::outbound::{self, Pinned};

/// A port that takes one connection, agrees to TLS the way a Postgres server
/// does (`S`), and hangs up: the client has built its TLS config by then.
async fn agrees_to_tls_and_hangs_up() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("an address").port();

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("a connection");
        let mut request = [0_u8; 8];

        socket.read_exact(&mut request).await.ok();
        socket.write_all(b"S").await.ok();
    });

    port
}

#[tokio::test]
async fn every_tls_client_builds_its_config_with_a_named_provider() {
    let mut config = AppConfig::test_default();

    // lettre: a host that is not local gets STARTTLS, whose config is built here.
    config.smtp_host = "smtp.example.test".to_owned();
    assert!(matches!(
        Mailer::from_config(&config),
        Ok(Mailer::Smtp { .. })
    ));

    // `object_store` 0.14, and the `reqwest` 0.13 client it builds.
    config.storage_endpoint = "https://s3.example.test".to_owned();
    assert!(matches!(
        ObjectStorage::from_config(&config),
        ObjectStorage::S3 { .. }
    ));

    // `reqwest` 0.12, the integration test call: built, then refused a
    // connection by a port nothing listens on.
    let closed = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = closed.local_addr().expect("an address").port();
    drop(closed);

    let url = Url::parse(&format!("https://127.0.0.1:{port}/")).expect("a URL");
    let pinned = Pinned {
        addresses: vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    };
    let sent = outbound::send(
        HttpMethod::Get,
        &url,
        &pinned,
        None,
        "b14",
        Duration::from_secs(5),
    )
    .await;
    assert!(sent.is_err());

    // sqlx: TLS required, against a server that agrees to it and leaves.
    let options = PgConnectOptions::new()
        .host("127.0.0.1")
        .port(agrees_to_tls_and_hangs_up().await)
        .ssl_mode(PgSslMode::Require)
        .disable_statement_logging();
    assert!(sqlx::PgConnection::connect_with(&options).await.is_err());
}
