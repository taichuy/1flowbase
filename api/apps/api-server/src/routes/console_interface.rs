#[cfg_attr(test, api_test_selection::group(contracts))]
#[cfg(test)]
pub(crate) use api_host_kernel::routes::console_interface::invoke_non_create as invoke;
#[cfg_attr(test, api_test_selection::group(core, contracts, routes))]
#[cfg(test)]
pub use api_host_kernel::routes::console_interface::*;
