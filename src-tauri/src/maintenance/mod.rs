pub mod auth;
pub mod commands;
pub mod community;
mod gitlab;
pub(crate) mod hosting;
pub(crate) mod preflight;
mod publish;
mod rehearsal;
pub mod storage;

pub(crate) use publish::campus_config_url;
