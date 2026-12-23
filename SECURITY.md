# Security

## Reporting a problem

Please do not open a public issue. Use
[private vulnerability reporting](https://github.com/diegonighty/muelle/security/advisories/new)
instead. Only the latest version is supported.

Muelle has not had an independent security audit.

## Design

**Servers.** The key of a server is checked during the handshake, before any credential is
sent. Unknown keys are shown to the user. Changed and revoked keys are refused, with no
button to continue anyway. RSA signatures based on SHA-1 are not accepted.

**Credentials.** Passwords and passphrases are stored only on request, in Windows
Credential Manager, the macOS Keychain or the Secret Service on Linux. They are erased from the
memory of the engine after use. The interface handles them while they are typed, and
cannot guarantee the same. A saved secret is deleted when the address, port, user or
authentication of its connection changes. A password is never sent as the answer to
another question, such as a one-time code.

**Files.** Servers are not trusted to name files. Names that would leave the destination
folder, or that mean something special to Windows, are rejected. Links inside folders are
skipped when copying and never followed when deleting. Deleting on this computer uses the
recycle bin. Deleting on a server is permanent.

**Editing.** Remote files always open in a text editor, and never in the program associated
with them, which could run them. Only files of this computer can be opened with another
program, and only after you pick it. Choosing another program in the settings is up to you. The
copies are in a folder that only your user can read.

**Dragging out.** The names in dragged folders go through the same checks as in a download.
Programs that receive files can read only those that were dropped on them.

**Interface.** It has a strict content security policy, loads nothing from the network and
can only call the commands of the application.

**Updates.** An update is installed only when you ask for it, and only if it is signed with
the key whose public half is in `src-tauri/tauri.conf.json`. Looking for updates asks GitHub
for a file, and sends nothing about you or your servers. It can be turned off in the settings.

**No password.** This option sends the user name and no credential. It works only if the
server, or a proxy in front of it, lets you in for another reason.

**AI agents.** They are off by default, and each server has to be made available. Requests
arrive through a pipe or socket that other users cannot use and the network cannot reach.
Questions show invisible characters, so that a command cannot pretend to be another one.
They act as the user of the connection, unless you choose, for each server, that they follow the
user of your terminal, which may be root.
[docs/AGENTS.md](docs/AGENTS.md) describes the permissions and their limits.

## Out of scope

Programs running as the same user can read what Muelle can read. It does not try to
protect against them.
