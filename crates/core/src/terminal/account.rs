//! Finds out who is using a terminal, after `su` or `sudo`.
//!
//! The shell of a terminal and the commands run without one are children of the
//! same process of the SSH server. Starting there, the list of processes tells
//! which program would receive the keystrokes.

use std::collections::HashMap;

use serde::Serialize;

use crate::{Error, Result};

/// Prints the SSH server process, the user who logged in, and every process.
///
/// `exec sh` keeps the parent and works from any login shell.
pub(crate) const PROBE: &str = "exec sh -c 'echo \"$PPID $(id -u)\"; exec ps -A -o pid= -o ppid= \
                                -o pgid= -o tpgid= -o uid= -o tty= -o user= -o args='";

const SHELLS: [&str; 7] = ["bash", "zsh", "sh", "dash", "ash", "ksh", "fish"];

/// An account of the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// Numeric identifier.
    pub uid: u32,
    /// Name, which `ps` may have shortened.
    pub name: String,
}

/// Who would run something typed in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Occupant {
    /// The user who logged in.
    Login,
    /// Someone else, whose shell is waiting for a command.
    Other(Account),
    /// A program that is not a shell, in a terminal that belongs to someone else.
    Busy,
}

struct Process<'a> {
    pid: i64,
    parent: i64,
    group: i64,
    /// Process group that receives the keystrokes of the terminal.
    foreground: i64,
    uid: u32,
    terminal: &'a str,
    user: &'a str,
    arguments: &'a str,
}

impl<'a> Process<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let mut rest = line;
        let mut field = || {
            let (field, after) = rest.trim_start().split_once(char::is_whitespace)?;
            rest = after;
            Some(field)
        };
        Some(Self {
            pid: field()?.parse().ok()?,
            parent: field()?.parse().ok()?,
            group: field()?.parse().ok()?,
            foreground: field()?.parse().ok()?,
            uid: field()?.parse().ok()?,
            terminal: field()?,
            user: field()?,
            arguments: rest.trim(),
        })
    }

    fn has_terminal(&self) -> bool {
        !matches!(self.terminal, "?" | "-" | "??")
    }

    /// Whether it is a shell that reads commands from its terminal.
    fn is_interactive_shell(&self) -> bool {
        let mut words = self.arguments.split_whitespace();
        let Some(program) = words.next() else {
            return false;
        };
        let program = program.strip_prefix('-').unwrap_or(program);
        let name = program.rsplit('/').next().unwrap_or(program);
        // Anything else is a script, or a command given with `-c`.
        SHELLS.contains(&name)
            && words.all(|word| {
                word.starts_with("--") || (word.starts_with('-') && !word.contains('c'))
            })
    }
}

/// Understands the output of [`PROBE`].
pub(crate) fn occupant(output: &str) -> Result<Occupant> {
    let unknown = || Error::TerminalUnknown;
    let (header, list) = output.split_once('\n').ok_or_else(unknown)?;
    let (server, login) = header.trim().split_once(' ').ok_or_else(unknown)?;
    let server: i64 = server.parse().map_err(|_| unknown())?;
    let login: u32 = login.parse().map_err(|_| unknown())?;
    let processes: Vec<_> = list.lines().filter_map(Process::parse).collect();
    if processes.is_empty() {
        return Err(unknown());
    }

    let mut children: HashMap<i64, Vec<&Process>> = HashMap::new();
    for process in &processes {
        children.entry(process.parent).or_default().push(process);
    }
    let mut shells = Vec::new();
    let mut hidden = false;
    // Nearest first. `sudo` may open a second terminal inside the first one, and
    // only the outer one says where the keystrokes go if it was suspended.
    let mut level = vec![server];
    while !level.is_empty() {
        level = level
            .iter()
            .filter_map(|pid| children.remove(pid))
            .flatten()
            .map(|process| {
                if process.has_terminal() {
                    // Some servers do not show the processes of other users.
                    hidden |= !processes.iter().any(|p| p.group == process.foreground);
                    if process.is_interactive_shell() {
                        shells.push(process);
                    }
                }
                process.pid
            })
            .collect();
    }

    Ok(
        match shells.iter().find(|shell| shell.group == shell.foreground) {
            Some(shell) if shell.uid == login => Occupant::Login,
            Some(shell) => Occupant::Other(Account {
                uid: shell.uid,
                name: shell.user.to_owned(),
            }),
            None if hidden || shells.iter().any(|shell| shell.uid != login) => Occupant::Busy,
            None => Occupant::Login,
        },
    )
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use super::*;

    fn root() -> Occupant {
        Occupant::Other(Account {
            uid: 0,
            name: "root".to_owned(),
        })
    }

    fn check(processes: &str) -> Occupant {
        occupant(&format!("100 1000\n{processes}")).unwrap()
    }

    #[test]
    fn login_shell_should_belong_to_the_login() {
        let list = "100 1 100 -1 1000 ? diego sshd: diego@pts/0
                    101 100 101 101 1000 pts/0 diego -bash
                    102 100 102 -1 1000 ? diego ps -A";
        assert_eq!(check(list), Occupant::Login);
    }

    #[test]
    fn no_terminal_should_mean_the_login() {
        assert_eq!(check("102 100 102 -1 1000 ? diego ps -A"), Occupant::Login);
    }

    #[test]
    fn su_should_be_followed() {
        let list = "101 100 101 103 1000 pts/0 diego -bash
                    102 101 102 103 0 pts/0 root su -
                    103 102 103 103 0 pts/0 root -bash";
        assert_eq!(check(list), root());
    }

    #[test]
    fn sudo_with_its_own_terminal_should_be_followed() {
        let list = "101 100 101 102 1000 pts/0 diego -bash
                    102 101 102 102 0 pts/0 root sudo -i
                    103 102 103 104 0 pts/1 root sudo -i
                    104 103 104 104 0 pts/1 root -bash";
        assert_eq!(check(list), root());
    }

    #[test]
    fn suspended_sudo_should_not_count() {
        let list = "101 100 101 101 1000 pts/0 diego -bash
                    102 101 102 101 0 pts/0 root sudo -i
                    103 102 103 104 0 pts/1 root sudo -i
                    104 103 104 104 0 pts/1 root -bash";
        assert_eq!(check(list), Occupant::Login);
    }

    #[test]
    fn program_of_root_should_be_busy() {
        let list = "101 100 101 104 1000 pts/0 diego -bash
                    102 101 102 104 0 pts/0 root su -
                    103 102 103 104 0 pts/0 root -bash
                    104 103 104 104 0 pts/0 root vim /etc/hosts";
        assert_eq!(check(list), Occupant::Busy);
    }

    #[test]
    fn script_of_root_should_be_busy() {
        let list = "103 100 103 104 0 pts/0 root -bash
                    104 103 104 104 0 pts/0 root bash install.sh";
        assert_eq!(check(list), Occupant::Busy);
    }

    #[test]
    fn password_question_should_still_belong_to_the_login() {
        let list = "101 100 101 102 1000 pts/0 diego -bash
                    102 101 102 102 0 pts/0 root su -";
        assert_eq!(check(list), Occupant::Login);
    }

    #[test]
    fn hidden_processes_should_be_busy() {
        assert_eq!(
            check("101 100 101 103 1000 pts/0 diego -bash"),
            Occupant::Busy
        );
    }

    #[test]
    fn terminals_of_other_connections_should_not_count() {
        let list = "101 100 101 101 1000 pts/0 diego -bash
                    201 200 201 201 0 pts/1 root -bash";
        assert_eq!(check(list), Occupant::Login);
    }

    #[test]
    fn missing_list_should_be_an_error() {
        assert!(occupant("100 1000\n").is_err());
        assert!(occupant("ps: bad option").is_err());
    }
}
