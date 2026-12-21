//! Social networks: linking the user's own accounts and publishing videos on them through
//! each network's official API.

pub mod account;
pub mod caption;
mod http;
pub mod instagram;
pub mod network;
mod oauth;
pub mod post;
#[cfg(test)]
mod tests;
mod tiktok;
mod x;
mod youtube;
