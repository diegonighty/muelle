# Muelle

An SSH terminal and a two-pane SFTP file manager in one window, at the same time.

![The terminals of two servers side by side, above the files of this computer and of one of them](docs/screenshot.png)

Muelle is a small desktop application written in Rust. It is an early version: it is
tested on Windows, and built and tested automatically on macOS and Linux, where nobody
has used the window much yet.

## What it does

- **Terminal and files together.** Your computer on one side, the server on the other and
  the shell above or next to them.
- **Arrange it your way.** Drag panels to put them side by side, in a grid or in windows of their
  own, even from several servers, without interrupting what runs in them.
- **Easy transfers.** Drag files between the panes or from the file explorer. Whole folders
  work too.
- **Drag files out.** On Windows, drop files and folders of the server straight into the file
  explorer. They are copied from there, without a temporary download.
- **Edit in place.** Double-click a remote file to open it in your own editor. Each time you
  save, it is uploaded.
- **Works with Cloudflare One and Tailscale SSH.** Connect without a password or a key when
  the network already knows who you are.
- **Updates itself.** On Windows, new versions are one click away, and their signature is
  verified before installing them.
- **A transfer queue you can trust.** Pause, resume, retry and cancel. Files get their
  final name only once they are complete.
- **Follows your shell.** The remote pane can go wherever you `cd`, if your shell reports
  its folder ([how to](docs/CONFIGURATION.md#following-the-folder-of-the-terminal)).
- **Made for OLED.** The default theme is true black.
- **Access for AI agents, on your terms.** Agents such as Claude Code can use the servers
  you choose, over MCP, without ever seeing a password or a key. See [docs/AGENTS.md](docs/AGENTS.md).
- English and Spanish.

## Security

- Servers are verified against `~/.ssh/known_hosts` before any credential is sent. A server
  whose key changed is refused.
- Passwords and passphrases are kept only in the credential store of the operating system,
  and only if you ask for it.
- File names sent by a server are checked, so it cannot write outside the folder you chose.
- There is no telemetry. Muelle connects to your servers, and to GitHub to look for new
  versions, which you can turn off.

[SECURITY.md](SECURITY.md) explains the design and how to report a problem.

## Install

**Windows:** download the installer from the
[latest release](https://github.com/diegonighty/muelle/releases/latest). It is not signed yet,
so Windows may warn you before opening it.

**macOS and Linux:** there are no installers yet. Build it with [Rust](https://rustup.rs) 1.90 or newer,
[Node.js](https://nodejs.org) 22 or newer and the
[system libraries that Tauri needs](https://tauri.app/start/prerequisites/):

```sh
git clone https://github.com/diegonighty/muelle
cd muelle
npm ci
npm run tauri build
```

The installer is written to `target/release/bundle`.

## Not there yet

- Servers that ask for a one-time code besides the password
- Jump hosts and port forwarding
- Dragging files out of the window on macOS and Linux

## Documentation

- [Configuration](docs/CONFIGURATION.md)
- [AI agents](docs/AGENTS.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Contributing](CONTRIBUTING.md)

## License

[MIT](LICENSE)
