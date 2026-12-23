# Configuration

Muelle keeps its files in one folder:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\io.github.diegonighty.muelle` |
| macOS | `~/Library/Application Support/io.github.diegonighty.muelle` |
| Linux | `~/.config/io.github.diegonighty.muelle` |

- `settings.json`: settings
- `profiles.json`: connections, without passwords
- `agent.log`: what AI agents asked for

Set `MUELLE_CONFIG_DIR` to use another folder. Set `MUELLE_LOG` to `debug` to print
diagnostics, using the syntax of
[`tracing`](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html).

## Settings

The window covers the common settings. The rest can be changed in `settings.json` while
Muelle is closed. The file only needs the values you want to change. All defaults are in
[`defaults.json`](../crates/core/config/defaults.json).

### `general`

| Setting | Meaning |
| --- | --- |
| `language` | `auto`, `en` or `es` |
| `confirmDelete` | Ask before deleting |
| `showHidden` | Show hidden files |

### `appearance`

| Setting | Meaning |
| --- | --- |
| `theme` | `oled` or `slate` |
| `view` | `terminal`, `both` or `files` |
| `layout` | `stacked` or `side` |
| `splitRatio` | Share of the terminal, from 0.1 to 0.9 |
| `arrangement` | Panels of a new connection, as they were last left. While it is `null`, the three values above decide |

### `terminal`

| Setting | Meaning |
| --- | --- |
| `termType` | Value of `TERM` on the server |
| `fontFamily`, `fontSize`, `lineHeight` | Font |
| `scrollback` | Lines of history |
| `cursorBlink` | Blinking cursor |
| `flowControlBytes` | Output that may wait to be drawn before Muelle stops reading |

### `connection`

| Setting | Meaning |
| --- | --- |
| `defaultPort` | Port suggested for new connections |
| `connectTimeoutSecs` | Time allowed to connect |
| `keepaliveIntervalSecs`, `keepaliveMax` | How a lost connection is detected. An interval of 0 disables it |
| `windowBytes` | SSH window. A larger one is faster on distant servers |
| `knownHostsPath` | File of trusted servers, in OpenSSH format |
| `agentPath` | Socket or pipe of the SSH agent, if it is not the usual one |

### `transfers`

| Setting | Meaning |
| --- | --- |
| `parallelJobs` | Items of the queue at the same time. Applies after a restart |
| `channels` | SFTP channels that share the work. More are faster on distant servers, but servers limit them, often to 10 |
| `filesPerChannel` | Files of a folder at the same time in each channel |
| `requestsInFlight`, `requestBytes` | SFTP requests sent without waiting, and their size |
| `requestTimeoutSecs` | Time allowed for each answer |
| `bufferBytes` | Copy buffer |
| `progressIntervalMs` | Time between progress updates |
| `partialSuffix` | Suffix of unfinished files |
| `preserveTimes` | Keep the modification date |

### `editing`

| Setting | Meaning |
| --- | --- |
| `editor` | Text editor for the files of both sides. It has to be a graphical one |
| `systemEditors` | What to try, in order, when `editor` is empty |
| `watchIntervalMs` | Time between checks for saved changes |
| `maxFileBytes` | Largest file that can be opened |

### `updates`

| Setting | Meaning |
| --- | --- |
| `checkAutomatically` | Look for a new version when Muelle starts |

### `agent`

| Setting | Meaning |
| --- | --- |
| `enabled` | Accept [AI agents](AGENTS.md) |
| `approvalTimeoutSecs` | Time you have to answer. Silence is a no |
| `commandTimeoutSecs`, `maxCommandTimeoutSecs` | Time a command may run, by default and at most |
| `maxOutputBytes` | Output returned to the agent, for each stream |

## Cloudflare One and Tailscale SSH

Both can let you in because the network knows who you are. Connect this computer to the
network first, use the address of the server there, and choose **No password** as the
authentication.

In Cloudflare One this is called Access for Infrastructure. If `ssh user@address` works in a
terminal without asking for anything, it works in Muelle too.

## Opening files of this computer

Double-click a file, or press F4, to open it in the text editor. On Windows, Muelle asks
which program to use if you have not chosen an editor. **Open with…**, in the menu of the
file, always asks.

## Editing remote files

Double-click a file, or press F4. A copy opens in the editor, and Muelle
uploads it each time you save.

- If the file also changed on the server, Muelle asks before replacing it.
- Without a connection, the change waits until you connect again.
- Copies are deleted when Muelle closes, except the ones with changes that were not
  uploaded. Those stay in a folder that starts with `muelle-`, in the temporary folder of the
  system. So do all of them if Muelle is closed by force.

## Movement

Muelle follows the system: if you turn off animations there, it stops using them.

## Following the folder of the terminal

The link button of the remote pane works when the shell reports its folder with the
sequence known as OSC 7. Fish does it on its own. For Bash, add this to `~/.bashrc` on the
server:

```bash
PROMPT_COMMAND='printf "\e]7;file://%s%s\e\\" "$HOSTNAME" "$PWD"'
```

For Zsh, add this to `~/.zshrc`:

```zsh
precmd() { printf '\e]7;file://%s%s\e\\' "$HOST" "$PWD" }
```

## Languages and themes

Both are part of the interface, so changing them means building Muelle:

- A language is a file in `ui/src/locales`. Copy `en.json`, name it after the language
  code and translate it.
- A theme is a block in `ui/src/themes.css`, listed in `ui/src/lib/themes.ts`.
