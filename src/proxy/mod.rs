pub mod handler;
pub mod stream;
pub mod transport;

/// Max bytes to capture for debug request/response body (~6 MB, enough for 1M tokens).
pub const DEBUG_BODY_MAX: usize = 6_000_000;

pub use crate::interfaces::build_proxy_router as proxy_router;
