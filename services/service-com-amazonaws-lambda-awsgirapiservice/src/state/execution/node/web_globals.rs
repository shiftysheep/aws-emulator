// SPDX-License-Identifier: CC0-1.0

//! The WHATWG GLOBALS a managed node runtime defines beside the language's own.
//!
//! Not written here: the global surface a managed `nodejs*` runtime promises — the structured
//! clone, the error class a web API raises, the event pair and target, the byte container and
//! the fetch types — is the same for every service of this emulator that runs caller-supplied
//! Node.js code, so it is the source this emulator keeps ONCE for all of them
//! ([`::service_common::node_guest_modules::web_globals`]). What stays this runtime's own is
//! WHEN it is installed and WHAT it is handed: [`super::runtime`] calls the installer with
//! this runtime's own `require` before a line of the deployment package is loaded, which is
//! where a managed runtime has these names, and takes it off the global object again as soon
//! as it has run.

pub(super) use ::service_common::node_guest_modules::web_globals::WEB_GLOBALS_SOURCE;
