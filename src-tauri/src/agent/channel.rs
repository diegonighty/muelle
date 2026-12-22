//! The private channel between `muelle mcp` and the application.
//!
//! It is a Unix socket or a Windows named pipe, so nothing is reachable from the
//! network or from a web page. Its address is published in the configuration
//! directory, which other users cannot read on Windows. On Unix, other users can
//! see the socket but lack the permission to connect to it.

use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};

const ADDRESS_FILE: &str = "agent.json";

#[derive(Serialize, Deserialize)]
struct Address {
    address: String,
}

/// Both directions of a connection.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// Connects to the application, if it is running and accepts agents.
pub async fn connect(directory: &Path) -> io::Result<Box<dyn Stream>> {
    let published = tokio::fs::read(directory.join(ADDRESS_FILE)).await?;
    let Address { address } = serde_json::from_slice(&published)?;
    platform::connect(&address).await
}

pub struct Listener {
    platform: platform::Listener,
}

impl Listener {
    /// Starts listening and publishes the address.
    pub fn bind(directory: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(directory)?;
        let (platform, address) = platform::Listener::bind(directory)?;
        let published = serde_json::to_vec(&Address { address })?;
        std::fs::write(directory.join(ADDRESS_FILE), published)?;
        Ok(Self { platform })
    }

    pub async fn accept(&mut self) -> io::Result<Box<dyn Stream>> {
        self.platform.accept().await
    }
}

#[cfg(windows)]
mod platform {
    use std::{io, path::Path, time::Duration};

    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
    use uuid::Uuid;

    use super::Stream;

    /// All instances of the pipe are taken for a moment.
    const ERROR_PIPE_BUSY: i32 = 231;
    const RETRY_DELAY: Duration = Duration::from_millis(50);

    pub async fn connect(address: &str) -> io::Result<Box<dyn Stream>> {
        loop {
            match ClientOptions::new().open(address) {
                Ok(client) => return Ok(Box::new(client)),
                Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(RETRY_DELAY).await;
                }
                Err(error) => return Err(error),
            }
        }
    }

    pub struct Listener {
        address: String,
        next: NamedPipeServer,
    }

    impl Listener {
        pub fn bind(_directory: &Path) -> io::Result<(Self, String)> {
            // An unpredictable name keeps other programs from taking it first.
            let address = format!(r"\\.\pipe\muelle-{}", Uuid::new_v4());
            // By default only the same user, administrators and the system may
            // write to a pipe, and remote computers are rejected.
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&address)?;
            let listener = Self {
                address: address.clone(),
                next,
            };
            Ok((listener, address))
        }

        pub async fn accept(&mut self) -> io::Result<Box<dyn Stream>> {
            self.next.connect().await?;
            let next = ServerOptions::new().create(&self.address)?;
            Ok(Box::new(std::mem::replace(&mut self.next, next)))
        }
    }
}

#[cfg(unix)]
mod platform {
    use std::{io, os::unix::fs::PermissionsExt, path::Path};

    use tokio::net::{UnixListener, UnixStream};

    use super::Stream;

    const SOCKET_FILE: &str = "agent.sock";
    const OWNER_ONLY: u32 = 0o600;

    pub async fn connect(address: &str) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(UnixStream::connect(address).await?))
    }

    pub struct Listener(UnixListener);

    impl Listener {
        pub fn bind(directory: &Path) -> io::Result<(Self, String)> {
            let path = directory.join(SOCKET_FILE);
            // A socket left behind by an earlier run would block the new one.
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
            let listener = UnixListener::bind(&path)?;
            std::fs::set_permissions(&path, PermissionsExt::from_mode(OWNER_ONLY))?;
            Ok((Self(listener), path.display().to_string()))
        }

        pub async fn accept(&mut self) -> io::Result<Box<dyn Stream>> {
            let (stream, _) = self.0.accept().await?;
            Ok(Box::new(stream))
        }
    }
}
