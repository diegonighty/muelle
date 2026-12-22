//! Recognizes commands that are safe to run without asking.
//!
//! This is a short list of commands that only report on the state of a server,
//! not an attempt to understand shell scripts. Whatever is not recognized is
//! considered risky, which costs a question and nothing else.
//!
//! Commands that print the contents of files are left out on purpose: they do no
//! harm to the server, but could hand its secrets to whoever reads the output.

/// Whether a shell command only reports harmless information.
#[must_use]
pub fn is_low_risk(command: &str) -> bool {
    let Some(tokens) = tokenize(command) else {
        return false;
    };
    let mut stage = Vec::new();
    let mut piped = false;
    for token in tokens.iter().chain([&Token::Then]) {
        match token {
            Token::Word(word) => stage.push(word.as_str()),
            Token::Then | Token::Pipe => {
                let safe = if piped {
                    is_filter(&stage)
                } else {
                    is_report(&stage)
                };
                if !safe {
                    return false;
                }
                stage.clear();
                piped = *token == Token::Pipe;
            }
        }
    }
    true
}

#[derive(Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Pipe,
    /// `;`, `&&` or `||`.
    Then,
}

/// Splits a command, or returns `None` if it uses anything beyond plain words,
/// quotes and simple operators.
fn tokenize(command: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut word: Option<String> = None;
    let mut characters = command.trim().chars().peekable();
    while let Some(character) = characters.next() {
        let operator = match character {
            ' ' => None,
            ';' => Some(Token::Then),
            '|' if characters.next_if_eq(&'|').is_some() => Some(Token::Then),
            '|' => Some(Token::Pipe),
            '&' => {
                // A single one would leave the command running in the background.
                characters.next_if_eq(&'&')?;
                Some(Token::Then)
            }
            '\'' | '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match characters.next()? {
                        end if end == character => break,
                        // Expansions happen inside double quotes too.
                        '$' | '`' | '\\' | '!' => return None,
                        inner if inner.is_control() => return None,
                        inner => word.push(inner),
                    }
                }
                continue;
            }
            plain if plain.is_ascii_alphanumeric() || "_-./:=,+@%~".contains(plain) => {
                word.get_or_insert_default().push(plain);
                continue;
            }
            // Expansions, redirections, wildcards, line breaks and the rest.
            _ => return None,
        };
        tokens.extend(word.take().map(Token::Word));
        tokens.extend(operator);
    }
    tokens.extend(word.map(Token::Word));
    Some(tokens)
}

/// Commands that start a pipeline.
fn is_report(stage: &[&str]) -> bool {
    let Some((program, arguments)) = stage.split_first() else {
        return false;
    };
    let only = |allowed: &[&str]| arguments.iter().all(|argument| allowed.contains(argument));
    match *program {
        "cd" | "ls" | "df" | "stat" | "id" | "uname" | "which" | "echo" => true,
        // `--files0-from` prints the contents of a file in its errors.
        "du" => !arguments.iter().any(|argument| argument.starts_with("--f")),
        "pwd" | "whoami" | "groups" | "nproc" | "arch" | "uptime" | "who" => arguments.is_empty(),
        "hostname" => only(&["-f", "-I", "-s"]),
        "free" | "lsblk" => only(&["-b", "-k", "-m", "-g", "-h", "-f"]),
        // Other options set the clock.
        "date" => arguments
            .iter()
            .all(|argument| argument.starts_with('+') || ["-u", "-R"].contains(argument)),
        // Other options show the environment of processes.
        "ps" => only(&["aux", "ax", "-e", "-A", "-ef"]),
        // `ss -K` closes connections.
        "ss" | "netstat" => arguments.iter().all(|argument| {
            argument.strip_prefix('-').is_some_and(|flags| {
                !flags.is_empty() && flags.chars().all(|c| "tulnpa".contains(c))
            })
        }),
        "docker" => arguments.split_first().is_some_and(|(action, options)| {
            ["ps", "images"].contains(action)
                && options.iter().all(|option| ["-a", "-q"].contains(option))
        }),
        "systemctl" => arguments.split_first().is_some_and(|(action, rest)| {
            [
                "status",
                "is-active",
                "is-enabled",
                "is-failed",
                "list-units",
                "list-timers",
            ]
            .contains(action)
                && rest.iter().all(|argument| {
                    !argument.starts_with('-')
                        || ["--no-pager", "--failed", "--all"].contains(argument)
                })
        }),
        _ => false,
    }
}

/// Commands that receive the output of another one. They must not open files.
fn is_filter(stage: &[&str]) -> bool {
    let Some((program, arguments)) = stage.split_first() else {
        return false;
    };
    let flags = |allowed: &str, argument: &str| {
        argument.strip_prefix('-').is_some_and(|flags| {
            !flags.is_empty() && flags.chars().all(|flag| allowed.contains(flag))
        })
    };
    match *program {
        "grep" => {
            let mut patterns = 0;
            for argument in arguments {
                if !argument.starts_with('-') {
                    patterns += 1;
                } else if !flags("ivcnEFwo", argument) {
                    return false;
                }
            }
            // A second one would be a file.
            patterns == 1
        }
        "wc" => arguments.iter().all(|argument| flags("lcwm", argument)),
        "head" | "tail" => match arguments {
            [] => true,
            [count] => flags("n0123456789", count),
            ["-n", count] => count.parse::<u32>().is_ok(),
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_should_be_low_risk() {
        for command in [
            "ls",
            "ls -la /var/www",
            "ls -la '/srv/my site'",
            "df -h; free -m",
            "cd /var/www && ls -la",
            "ps aux | grep nginx | head -n 5",
            "ps aux | grep -i \"php fpm\" | wc -l",
            "systemctl status nginx --no-pager",
            "docker ps -a",
            "ss -tulpn",
            "date +%F",
        ] {
            assert!(is_low_risk(command), "{command}");
        }
    }

    #[test]
    fn everything_else_should_be_risky() {
        for command in [
            "",
            ";",
            "ls;",
            "ls |",
            "| ls",
            // Changes.
            "rm -rf /",
            "ls; rm x",
            "ls && rm x",
            "ls || rm x",
            "ls | sh",
            "ls | xargs rm",
            "ls | tee x",
            "ls & rm x",
            "ls\nrm x",
            "ls\rrm x",
            "ls > x",
            "ls >> ~/.ssh/authorized_keys",
            "sudo ls",
            "/tmp/ls",
            "PATH=/tmp ls",
            "date -s 2020-01-01",
            "hostname evil",
            "ss -K",
            "systemctl restart nginx",
            "systemctl -H other status",
            "systemctl status -H other",
            "docker rm -f web",
            "find / -delete",
            // Hidden commands.
            "ls $(rm x)",
            "ls `rm x`",
            "ls \"$(rm x)\"",
            "ls \"`rm x`\"",
            "echo $SECRET",
            "ls <(rm x)",
            "ls {a,b}",
            "ls *",
            "ls \\; rm",
            "ls 'open",
            "ls # comment",
            // Contents of files.
            "cat .env",
            "grep password config.php",
            "ls | grep -r password",
            "ls | grep password config.php",
            "ls | grep -f /etc/shadow x",
            "ls | head /etc/shadow",
            "ls | tail -n 5 /etc/shadow",
            "du --files0-from=/etc/shadow",
            "du --fil=/etc/shadow",
            "ps auxe",
            "ps e",
        ] {
            assert!(!is_low_risk(command), "{command:?}");
        }
    }
}
