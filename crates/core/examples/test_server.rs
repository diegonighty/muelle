//! Runs the test SSH server, to try the application without a real one.
//!
//! `cargo run -p muelle-core --example test_server -- 127.0.0.1:2222 /bin/bash`

#[path = "../tests/common/mod.rs"]
mod common;

#[tokio::main]
async fn main() {
    let mut arguments = std::env::args().skip(1);
    let address = arguments
        .next()
        .unwrap_or_else(|| "127.0.0.1:2222".to_owned());
    let options = common::Options {
        shell: arguments.next().map(Into::into),
        ..common::Options::default()
    };
    let server = common::TestServer::start_on(&address, options).await;
    println!(
        "{}@{} password: {}",
        common::USERNAME,
        server.address,
        common::PASSWORD
    );
    std::future::pending::<()>().await;
}
