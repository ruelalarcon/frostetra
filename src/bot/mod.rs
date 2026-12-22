use crate::tetris::model::Placement;
use serde::Serialize;

/// A ranked root placement and its optional, non-recursive line of play.
#[derive(Debug, Serialize)]
pub struct SuggestedMove {
    #[serde(flatten)]
    pub placement: Placement,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub continuation: Vec<Placement>,
}

pub mod behavior;
mod core;
mod options;
mod runner;
mod statistics;

pub use core::Bot;
pub use options::BotOptions;
pub use runner::BotRunner;
pub use statistics::Statistics;
