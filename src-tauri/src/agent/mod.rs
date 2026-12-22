//! Access to servers for AI agents, over the Model Context Protocol.
//!
//! An agent starts `muelle mcp` ([`mcp`]), which holds no credentials: it only
//! forwards requests to the running application through a private local channel
//! ([`channel`]). The application ([`broker`]) checks that the server is
//! available to agents, asks the user, does the work and records it ([`audit`]).

mod audit;
pub mod broker;
mod channel;
pub mod mcp;
mod protocol;
