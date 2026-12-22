# Contributing

Issues and pull requests are welcome. For a large change, please open an issue first.

## Run it

Install what the [README](README.md#install) lists, then:

```sh
npm ci
npm run tauri dev
```

You can try it without a server. This starts one that runs a shell in the current folder:

```sh
cargo run -p muelle-core --example test_server -- 127.0.0.1:2222 /bin/bash
```

It has no pseudo-terminal, so full-screen programs do not work. It accepts connections
only from the address given, with the credentials it prints. Use it only for tests.

Set `MUELLE_CONFIG_DIR` to a temporary folder to keep your own connections out of the way.

## Check it

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run check
npm test
```

The Rust tests need the `sftp-server` program of OpenSSH. On Windows it comes with Git.
The interface has to be built once, with `npm run build`, before compiling the desktop
shell.

`cargo test -p muelle-core --test openssh -- --ignored` runs against a real server. The
variables it needs are described in the file.

## Conventions

- Nothing configurable is written in the code: defaults go in
  `crates/core/config/defaults.json` and texts in `ui/src/locales`.
- Every text needs a translation in each language. A test checks it.
- Movement uses only transforms and opacity, and stops when the system asks for less.
- Comments explain why, not what.
- A change in behavior comes with a test.
