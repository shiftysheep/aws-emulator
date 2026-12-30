// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS this service announces a URL on: the one endpoint a client of this
//! emulator can resolve and dial.
//!
//! # The rule this module implements
//!
//! A URL this service hands a caller to DEREFERENCE AGAINST THIS EMULATOR — the trigger URL a
//! webhook publishes for a provider to POST to ([`crate::service::webhook_trigger`]) — is
//! published on the `host[:port]` the request that minted it reached this emulator at. That
//! address is the only one a client on the machine this process runs on resolves, so a URL
//! announced anywhere else is one no caller of this emulator can reach.
//!
//! The deep link an action's state reports reads the same address: a template of this
//! service's own catalog writes its origin as a substitution point rather than as a host
//! ([`crate::state::CATALOG_CONSOLE_PLACEHOLDER`]), so the authority of the resolved link is
//! this service's to compose and it composes the one a follower of the link can dial
//! ([`crate::state::action_urls`]). A listing publishes that template as the catalog holds it,
//! point and all, and a template a partner or a caller wrote keeps the host its own text
//! names, because that text is reported rather than composed.
//!
//! The reading is `service_common::data_plane_addressing`'s, in the order every data plane
//! served at the front door announces an address in, so this service cannot drift from the
//! others on which address that is:
//!
//! * the EMULATOR'S OWN endpoint the minting request addressed
//!   (`reached_emulator_endpoint`) comes from a client that resolves nothing else;
//! * a URL minted through any other request on an emulator that IS served on a port
//!   (`served_endpoint_authority`) is published on that port, the one address this process
//!   answers on, so a URL minted by an in-process call of another service names an address
//!   that service's own caller can reach too;
//! * an emulator served on no port at all has one base to name, the one
//!   `OperationContext::endpoint` reports for it — a host nothing resolves, which is the
//!   truth about an emulator serving no port, rather than a name of AWS's.
//!
//! Nothing here opens a connection or resolves a name: the function reads request parts
//! and returns a string.

use ::service_common::data_plane_addressing::{
    reached_emulator_endpoint, served_endpoint_authority, url_authority,
};
use ::smithy_server_runtime::OperationContext;

/// The `host[:port]` this emulator is reached at, for the request `ctx` is answering.
///
/// See the module note for the order the three readings are taken in. It is an authority
/// rather than a URL, because what a publisher appends to it is the whole of its own URL
/// (the scheme included: every listener of this process presents the core's certificate,
/// so an address it publishes is an HTTPS one whatever the endpoint base is written as).
#[must_use]
pub fn announced_authority(ctx: &OperationContext<'_>) -> String {
    let base = ctx.endpoint();
    reached_emulator_endpoint(
        &ctx.parts().uri.to_string(),
        ctx.parts()
            .headers
            .get(::http::header::HOST)
            .and_then(|host| host.to_str().ok()),
    )
    .or_else(|| served_endpoint_authority(base.as_str()))
    .unwrap_or_else(|| url_authority(base.as_str()).trim_end_matches('/').to_string())
}

/// The scheme every address this emulator announces is dialled over: each listener of this
/// process presents the core's certificate, so an address it publishes is an HTTPS one
/// whatever the endpoint base is written as.
const ANNOUNCED_SCHEME: &str = "https";

/// The ORIGIN this emulator is reached at for the request `ctx` is answering:
/// [`announced_authority`] with the scheme in front and no trailing slash, so whatever a
/// publisher appends to it — a path, a query, a fragment — follows unchanged.
///
/// The reading for a URL whose own text supplies everything after the authority, which is what
/// a resolved deep link is ([`crate::state::action_urls`]).
#[must_use]
pub fn announced_origin(ctx: &OperationContext<'_>) -> String {
    format!("{ANNOUNCED_SCHEME}://{}", announced_authority(ctx))
}
