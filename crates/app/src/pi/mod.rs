//! pi, the agent: each conversation's process and live state, and what its tools run with.
//!
//! That is a conversation's pi process and its live state ([`session`]), where pi runs (this
//! computer or an SSH host), its startup model, the prompts in its queue and what it last said
//! about each conversation, and the services its tools use on this computer: the sandbox and
//! project trust, SearXNG for web search and the document parsers.
//!
//! No view lives here: the chat, the sidebar and the Settings page show what these hold.

pub mod document_parsers;
pub mod place;
pub mod queued;
pub mod recall;
pub mod search_server;
pub mod security;
pub mod session;
pub mod startup;
pub mod token_rates;
