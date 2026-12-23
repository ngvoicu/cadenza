//! What a session with an agent is, whatever protocol the agent speaks and wherever it is shown.
//!
//! An adapter turns what the agent writes into an [`agent::Event`] and does each [`agent::Command`].
//! The [`engine::Engine`] stands between the two and the person, and says how things are.

pub mod agent;
pub mod config;
pub mod engine;
pub mod form;
pub mod key;
pub mod menu;
pub mod policy;
pub mod profile;
pub mod session;
pub mod settings;
pub mod tool;
pub mod transcript;

pub use cadenza_osc7501::text;
