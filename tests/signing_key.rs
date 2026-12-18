//! The server started with the example settings (deploy/env.example) refuses to start, and says how to make a key.

use std::process::Command;

#[test]
fn a_start_with_the_example_settings_is_refused() {
    let example = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/deploy/env.example")).unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_rmfakecloud"));
    server.env_clear().env("DATADIR", data.path()).env("LISTEN_ADDRESS", "127.0.0.1").env("PORT", "0").env("MQTT_PORT", "0");
    for line in example.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (name, value) = line.split_once('=').expect("NAME=value");
        server.env(name, value);
    }
    let out = server.output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("CHANGE_ME") && said.contains("openssl rand -base64 48"), "{said}");
    // refused before anything is written
    assert_eq!(std::fs::read_dir(data.path()).unwrap().count(), 0);
}
