# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions
follow [Semantic Versioning](https://semver.org).

## [Unreleased]

## [0.5.0] - 2026-12-22

### Added

- The terminal and each side of the files are panels: drag them by their name to put them next to
  each other, in a grid or in the same place, resize them, and double-click to maximize one
- Panels and whole tabs can be moved to windows of their own, by dragging them out, and back.
  Terminals keep their text and their shell, and files can be dragged between the windows
- Panels of several servers can share a tab, and their terminals can be shown in a grid
- Tabs can be reordered

### Changed

- **Layout** replaces the buttons that chose between the terminal and the files. New connections
  start with the last arrangement

## [0.4.0] - 2026-12-22

### Added

- A dangerous option, for each server, that lets AI agents act as the user of the open terminal,
  such as root after `su -`

## [0.3.0] - 2026-12-22

### Added

- Buttons to go back and forward between folders, also with Alt and the arrow keys

### Changed

- Transfers with distant servers are much faster: several channels share the work, and small
  files need fewer round trips
- Double-clicking a file opens it, on both sides. To copy files, drag them
- The buttons to move between folders are next to the path, below the name of each side
- `channels` and `filesPerChannel` replace the setting `parallelFiles`

### Removed

- The arrow buttons between the two sides, and **Upload** and **Download** in the menu

## [0.2.0] - 2026-12-22

### Added

- Connecting without a password or a key, for networks that already know who the user is,
  such as Cloudflare One or Tailscale SSH
- Opening the files of this computer in the text editor or, on Windows, in any program
- Choosing the text editor among the programs that Windows suggests
- Updating from the application itself, on Windows. Version 0.1.0 has to be updated by hand

## [0.1.0] - 2026-12-22

### Added

- SSH terminal and two-pane SFTP file manager in one window
- Transfer queue with pause, resume, retry and cancel
- Passwords, keys and the SSH agent, with host verification through `known_hosts`
- Access for AI agents over MCP, with permissions for each server and a log
- Dragging files and folders of the server out of the window, on Windows
- Editing remote files in a local editor, with a warning if they changed on the server
- Smooth movement when dragging, changing folders and rearranging the window
- True black and slate themes, in English and Spanish

[Unreleased]: https://github.com/diegonighty/muelle/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/diegonighty/muelle/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/diegonighty/muelle/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/diegonighty/muelle/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/diegonighty/muelle/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/diegonighty/muelle/releases/tag/v0.1.0
