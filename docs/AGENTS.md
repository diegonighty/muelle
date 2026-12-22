# AI agents

Muelle includes a [Model Context Protocol](https://modelcontextprotocol.io) server. An agent
can use it to work on your servers by name, while credentials stay in Muelle.

## Set it up

1. In Muelle, open the settings, turn on **Accept requests from AI agents** and save.
2. Copy the command shown there and run it. For Claude Code it looks like this:

   ```sh
   claude mcp add --scope user muelle -- /path/to/muelle mcp
   ```

3. Edit a connection and choose its **Access for AI agents**.

Muelle has to be open. If a server needs a password that is not saved, or is not trusted
yet, connect to it once in Muelle first.

## What an agent can do

| Tool | What it does |
| --- | --- |
| `list_servers` | Names and groups of the servers you made available |
| `list_directory` | Names, sizes and dates in a remote folder |
| `run_command` | Runs a shell command and returns its output |
| `upload`, `download` | Copies a file or folder. It appears in the transfer queue |

## What it needs you for

Each server has its own mode:

| Mode | Commands | Copies |
| --- | --- | --- |
| None (default) | The server is invisible to agents | |
| Always ask | You decide each time | You decide each time |
| Accept low-risk | Low-risk ones run on their own, you decide on the rest | You decide each time |
| Always allow | Run on their own | Run on their own |

**Low-risk** commands come from a short list that only report on the state of the server,
such as `ls`, `df`, `ps aux` or `systemctl status`, optionally filtered through `grep`,
`head`, `tail` or `wc`. The list is in [`risk.rs`](../crates/core/src/risk.rs). Anything
that is not recognized asks you. So do commands that print files, like `cat`: they are
harmless to the server but could expose its secrets.

**Always allow this command**, in the question itself, remembers that exact command for
that server. You can take it back by editing the connection. Changing the address, the
user or the authentication of a connection forgets all of them.

If you do not answer, it counts as a no.

## What to keep in mind

- The output of a server can contain text written by others, meant to trick the agent.
  **Always allow** removes the only barrier against that. Prefer it for disposable servers.
- Whatever an agent reads reaches the company that runs its model.
- Everything is recorded in `agent.log`, in the [configuration folder](CONFIGURATION.md),
  including what was denied and why something was allowed. Nothing runs if it cannot be
  recorded. Programs running as your user could still edit that file.
- Other programs of your user can also send requests while the feature is on. They are
  subject to the same modes and questions.
