//! Messages between `muelle mcp` and the application.
//!
//! Each connection carries one request and its reply, both as a line of JSON.
//! Closing the connection early cancels the request.

use muelle_core::{
    profile::{AgentAccess, Profile},
    risk,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Longest accepted request, in bytes.
pub const MAX_REQUEST_BYTES: u64 = 1024 * 1024;

/// Runs a command.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunCommand {
    /// Name of the server, as returned by `list_servers`.
    pub server: String,
    /// Shell command. It runs without a terminal and without input.
    pub command: String,
    /// Seconds to wait before stopping it.
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// Lists a directory.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListDirectory {
    /// Name of the server, as returned by `list_servers`.
    pub server: String,
    /// Directory on the server. Empty means the home directory.
    #[serde(default)]
    pub path: String,
}

/// Copies a file or folder between this computer and a server.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    /// Name of the server, as returned by `list_servers`.
    pub server: String,
    /// Absolute path of the file or folder to copy.
    pub source: String,
    /// Absolute path of the existing directory to copy it into.
    pub destination: String,
    /// Replace existing files. Without it, they make the copy fail.
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Request {
    ListServers,
    ListDirectory(ListDirectory),
    RunCommand(RunCommand),
    Upload(Copy),
    Download(Copy),
}

impl Request {
    /// The server it is about.
    pub fn server(&self) -> Option<&str> {
        match self {
            Self::ListServers => None,
            Self::ListDirectory(request) => Some(&request.server),
            Self::RunCommand(request) => Some(&request.server),
            Self::Upload(request) | Self::Download(request) => Some(&request.server),
        }
    }

    /// Finds a reason to go ahead without asking the user.
    pub fn granted_by(&self, profile: &Profile) -> Option<Permission> {
        match self {
            // Only names are visible.
            Self::ListServers | Self::ListDirectory(_) => Some(Permission::NotNeeded),
            _ if profile.agent_access == AgentAccess::Always => Some(Permission::Always),
            Self::RunCommand(request) => {
                if profile.agent_commands.contains(&request.command) {
                    Some(Permission::SavedCommand)
                } else if profile.agent_access == AgentAccess::LowRisk
                    && risk::is_low_risk(&request.command)
                {
                    Some(Permission::LowRisk)
                } else {
                    None
                }
            }
            Self::Upload(_) | Self::Download(_) => None,
        }
    }
}

/// Why a request was allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    /// It only shows names.
    NotNeeded,
    /// The user allowed this one.
    User,
    /// The user always allows this command on this server.
    SavedCommand,
    /// It was recognized as low-risk, on a server that accepts that.
    LowRisk,
    /// The user allows everything on this server.
    Always,
}

/// The result of a request, or an explanation the agent can act on.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reply {
    Ok(Value),
    Error(String),
}

#[cfg(test)]
mod tests {
    use muelle_core::profile::Auth;
    use uuid::Uuid;

    use super::*;

    fn granted(access: AgentAccess, request: &Request) -> Option<Permission> {
        request.granted_by(&Profile {
            id: Uuid::nil(),
            name: "web".to_owned(),
            group: String::new(),
            host: "example.com".to_owned(),
            port: 22,
            username: "deploy".to_owned(),
            auth: Auth::Agent,
            local_directory: None,
            remote_directory: None,
            agent_access: access,
            agent_commands: vec!["./deploy.sh".to_owned()],
            agent_follows_terminal: false,
        })
    }

    fn run(command: &str) -> Request {
        Request::RunCommand(RunCommand {
            server: "web".to_owned(),
            command: command.to_owned(),
            timeout_secs: None,
        })
    }

    fn upload() -> Request {
        Request::Upload(Copy {
            server: "web".to_owned(),
            source: "/a".to_owned(),
            destination: "/b".to_owned(),
            overwrite: false,
        })
    }

    #[test]
    fn ask_should_not_grant_even_low_risk_commands() {
        assert_eq!(granted(AgentAccess::Ask, &run("ls")), None);
    }

    #[test]
    fn low_risk_should_grant_only_low_risk_commands() {
        let access = AgentAccess::LowRisk;
        assert_eq!(granted(access, &run("ls")), Some(Permission::LowRisk));
        assert_eq!(granted(access, &run("rm x")), None);
        assert_eq!(granted(access, &upload()), None);
    }

    #[test]
    fn saved_commands_should_match_literally() {
        let access = AgentAccess::Ask;
        assert_eq!(
            granted(access, &run("./deploy.sh")),
            Some(Permission::SavedCommand)
        );
        assert_eq!(granted(access, &run("./deploy.sh; rm x")), None);
    }

    #[test]
    fn always_should_grant_everything() {
        assert_eq!(
            granted(AgentAccess::Always, &upload()),
            Some(Permission::Always)
        );
    }
}
