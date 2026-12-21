use std::io;

use thiserror::Error;

#[derive(Error, Debug)]
pub enum HostError {
    #[error("{0}")]
    Init(String),
    #[error("{0} (win32={1})")]
    Win32(String, u32),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl HostError {
    pub fn init(message: impl Into<String>) -> Self {
        Self::Init(message.into())
    }

    pub fn win32(message: &str, code: u32) -> Self {
        Self::Win32(message.to_string(), code)
    }
}
