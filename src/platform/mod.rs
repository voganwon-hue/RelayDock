pub mod single_instance;
pub mod url_scheme;

pub use single_instance::{InstanceCheck, SingleInstanceGuard, start_ipc_listener};
pub use url_scheme::{extract_deeplink_from_args, register_url_scheme_if_needed};
