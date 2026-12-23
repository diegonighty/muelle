# Architecture

```text
ui/              Interface: Svelte, TypeScript and xterm.js
src-tauri/       Desktop shell: windows, commands and the agent server
crates/core/     Engine: SSH, SFTP, transfers and settings
crates/shell/    Dragging files out and choosing programs. The only crate with unsafe code
```

The engine knows nothing about windows. The interface has no access to the disk or the
network: everything goes through the commands in `src-tauri/src/commands`.

## Connections

A session is two SSH connections to the same server:

- One for the shell, and for the commands of agents.
- One for files, with a channel to browse and others for transfers.

A large transfer therefore never delays what you type, and listings stay quick.

Connecting follows a fixed order: verify the key of the server, load the credentials,
authenticate. The file connection opens only after the first one succeeds.

## Terminal

Output travels to the interface as raw bytes. The interface acknowledges what it has
drawn, and the engine stops reading from the server when too much is waiting. A command
that prints without end therefore fills neither the memory nor the way of Ctrl+C.

## Transfers

A transfer first makes a plan: the list of folders and files. Each file is written under a
temporary name and renamed when it is complete. If a transfer is paused or fails, it
continues from the last point that is known to be written, as long as the source has not
changed. Up to a few megabytes for each channel may have to be sent again. Many requests are sent
without waiting for their answers, which is what makes SFTP fast on distant servers.

Distance is what usually limits the speed: a server lets only a few megabytes wait in each
channel, and every question takes a round trip. That is why a transfer uses several
channels, opened the first time they are needed, and a large upload is divided among them.
To see the effect without a distant server, add the delay on this computer:

```sh
cargo run --release -p muelle-core --example distant_server -- 200
```

## Dragging out

Inside the window, the interface draws the drag. When the pointer leaves, or another window
is in front, the system takes over, and it hands the drag back if the pointer returns.

Remote files are offered to Windows as descriptors and streams. The program that receives
them reads the streams, in the background, and each read becomes SFTP requests. The object
behind them lives in the multithreaded apartment of COM, and the drag has a thread of its
own, so a slow network never stops the window.

## Editing

A remote file is downloaded to a private folder and checked for changes until Muelle closes.
A change counts once the file looks the same twice in a row, because editors may write in
several steps. Uploads go through the transfer queue, after comparing the size and date of
the file on the server with the ones it had.

## Panels and windows

The terminal and each side of the files are panels. Each one is drawn once, in an element of its
own, and moving it means moving that element: `ui/src/lib/panels.svelte.ts`. How panels share
the space is a tree that knows nothing about them, in `layout.ts`.

The page of the main window opens the other windows with `window.open` and draws in them, so
they all share the same state and a terminal goes from one to another without noticing. They
have no permissions: the main window acts for them, and says which window a command is about.
Code that measures or listens has to use the window where the panel is, not the global one.
Closing the main window closes all of them.

## Movement

Only transforms and opacity are animated, in `ui/src/lib/motion.ts` and `app.css`.
Rearranging the panels uses view transitions: the terminal changes its size once, and the
browser slides a picture of it.

## Updates

`src-tauri/src/commands/updates.rs` reads `latest.json` from the latest release on GitHub. If
the version there is newer, the interface offers it. The installer is downloaded, its
signature verified, and then it replaces the program and opens it again.

## Agents

```text
agent ── standard input and output ── muelle mcp ── socket or pipe ── Muelle ── SSH ── server
```

`muelle mcp` is the same program without a window. It holds no credentials and makes no
decisions: it forwards each request over its own connection, and closing the connection
cancels the request. The application checks the permissions, asks the user, does the work
and records it. See `src-tauri/src/agent`.

A command normally has its own SSH channel. If the user allows acting as the user of the
terminal, `crates/core/src/terminal/account.rs` finds out from the list of processes who
would receive the keystrokes, and `typist.rs` types the command and reads its output between
two invisible marks.

## Errors

Every error has a stable code. The interface uses it to show a translated explanation, and
to decide what to do next, such as asking for a password.
