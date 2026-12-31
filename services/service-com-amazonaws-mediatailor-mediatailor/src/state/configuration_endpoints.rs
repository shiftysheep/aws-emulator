// SPDX-License-Identifier: CC0-1.0

//! WHERE a playback configuration's ad-insertion data plane is ANNOUNCED: the playback,
//! session-initialization and manifest endpoint prefixes every projection of a
//! configuration carries, built here and nowhere else.
//!
//! Each of those members is an address a CLIENT dials afterwards —
//! `SessionInitializationEndpointPrefix` is what a player POSTs to to start a session, and
//! the HLS and DASH `ManifestEndpointPrefix` members are where it then fetches the
//! personalized manifest — so each has to lead back to the process that serves them. They
//! follow the same reading every other announced data plane of this tree follows
//! ([`::service_common::data_plane_addressing`], read once in
//! [`announced_own_authority`]): the address this emulator is reached on when it has one,
//! and otherwise the host AWS itself publishes a configuration's ad-insertion endpoints on
//! ([`configuration_host`]), for a caller that resolves AWS's own names against an
//! emulator served on no port at all.
//!
//! The whole identity of the configuration stays in the PATH, so an announced address
//! survives being moved off AWS's hostname onto this emulator's. The choice is made ONCE,
//! by the write that stores the configuration, and persisted with it, so every later read
//! reports the stored prefixes unchanged.

use super::*;

/// The paths MediaTailor serves a configuration's three ad-insertion planes at: the
/// documented session (`/v1/session/..`), HLS (`/v1/master/..`) and DASH (`/v1/dash/..`)
/// prefixes, each followed by the configuration's generated path id and its name.
const SESSION_PATH_KIND: &str = "session";
const HLS_MANIFEST_PATH_KIND: &str = "master";
const DASH_MANIFEST_PATH_KIND: &str = "dash";

/// How many characters the two generated identifiers of a configuration's endpoints are
/// written as: the host label of the host AWS publishes them on, and the path id every
/// announced path carries. Both are the lengths the documented endpoint form uses.
const HOST_LABEL_CHARS: usize = 28;
const PATH_ID_CHARS: usize = 40;

/// The per-configuration identifiers MediaTailor's generated playback endpoints carry: a
/// host label and a path id, both derived from the configuration's ARN so they are stable
/// for the life of the configuration and distinct between configurations, and hashed from
/// domain-separated inputs so neither can be read off the other.
fn endpoint_ids(arn: &str) -> (String, String) {
    use sha2::{Digest, Sha256};
    let digest = |input: String| hex::encode(Sha256::digest(input.as_bytes()));
    let host_label = digest(format!("{arn}#endpoint-host"));
    let path_id = digest(format!("{arn}#endpoint-path"));
    (
        host_label[..HOST_LABEL_CHARS].to_string(),
        path_id[..PATH_ID_CHARS].to_string(),
    )
}

/// The host AWS ITSELF publishes a configuration's ad-insertion endpoints on, under the
/// partition DNS suffix `dns_suffix` — which this service announces only when it has no
/// own address to announce in its place (see the module docs).
///
/// Shaped like the real one: the configuration's own generated label, then the labels that
/// name this service in `region`, then the partition suffix.
pub fn configuration_host(arn: &str, region: &str, dns_suffix: &str) -> String {
    let (host_label, _) = endpoint_ids(arn);
    format!("{host_label}.{SERVICE_DNS_LABEL}.{region}.{dns_suffix}")
}

/// The endpoint prefixes ONE playback configuration is announced on: the pair of hosts and
/// the three plane paths under each, as the members of every projection of a configuration
/// carry them.
#[derive(Debug, Clone)]
pub struct ConfigurationEndpoints {
    pub playback: String,
    pub dual_stack_playback: String,
    pub session_initialization: String,
    pub dual_stack_session_initialization: String,
    pub hls_manifest: String,
    pub dual_stack_hls_manifest: String,
    pub dash_manifest: String,
    pub dual_stack_dash_manifest: String,
}

impl ConfigurationEndpoints {
    /// The prefixes the configuration `name`, whose ARN is `arn`, is ANNOUNCED on to the
    /// request in `ctx`, signed for `region`.
    ///
    /// An emulator with an own address to announce announces it for BOTH stacks: this
    /// process answers on one address, whichever IP stack a client reaches it over, so the
    /// dual-stack members name that same reachable address rather than a second host
    /// nothing answers on.
    pub fn announced(
        ctx: &::smithy_server_runtime::OperationContext<'_>,
        arn: &str,
        name: &str,
        region: &str,
    ) -> Self {
        let (single_stack, dual_stack) = match announced_own_authority(ctx) {
            Some(authority) => (authority.clone(), authority),
            None => (
                configuration_host(arn, region, SINGLE_STACK_DNS_SUFFIX),
                configuration_host(arn, region, DUAL_STACK_DNS_SUFFIX),
            ),
        };
        let (_, path_id) = endpoint_ids(arn);
        let host = format!("{PLAYBACK_SCHEME}{single_stack}");
        let dual_stack_host = format!("{PLAYBACK_SCHEME}{dual_stack}");
        let path = |kind: &str| format!("/v1/{kind}/{path_id}/{name}/");
        Self {
            session_initialization: format!("{host}{}", path(SESSION_PATH_KIND)),
            dual_stack_session_initialization: format!(
                "{dual_stack_host}{}",
                path(SESSION_PATH_KIND)
            ),
            hls_manifest: format!("{host}{}", path(HLS_MANIFEST_PATH_KIND)),
            dual_stack_hls_manifest: format!("{dual_stack_host}{}", path(HLS_MANIFEST_PATH_KIND)),
            dash_manifest: format!("{host}{}", path(DASH_MANIFEST_PATH_KIND)),
            dual_stack_dash_manifest: format!("{dual_stack_host}{}", path(DASH_MANIFEST_PATH_KIND)),
            playback: host,
            dual_stack_playback: dual_stack_host,
        }
    }
}
