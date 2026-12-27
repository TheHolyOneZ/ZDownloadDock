mod about;
mod run;

pub use about::{API, PluginAbout};
pub use run::{Limits, Web, about, ask};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PluginError {
    #[error("This file is not a plugin: {0}")]
    NotAPlugin(String),
    #[error("The description of this plugin is wrong: {0}")]
    Description(String),
    #[error("The plugin needed too long.")]
    TooSlow,
    #[error("The plugin needed too much memory.")]
    TooLarge,
    #[error("The plugin stopped with an error: {0}")]
    Broken(String),
    #[error("The plugin gave an answer that could not be read.")]
    Strange,
}

pub type PluginResult<T> = Result<T, PluginError>;
