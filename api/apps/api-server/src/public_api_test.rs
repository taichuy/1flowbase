#![recursion_limit = "256"]

extern crate self as api_server;

include!("lib.rs");

#[cfg(test)]
#[path = "_tests/private_root_support.rs"]
mod _tests;

// Exercise the real published HTTP surface in the public API target. The shared
// workflow document builder is also used by the native credential tests.
#[path = "_tests/application_public_api/workflow_credentials_fixture.rs"]
mod workflow_credentials_fixture;
#[path = "_tests/application_public_api/workflow_extension_interface.rs"]
mod workflow_extension_interface_tests;
#[path = "_tests/application_public_api/workflow_extension_routes.rs"]
mod workflow_extension_routes;
