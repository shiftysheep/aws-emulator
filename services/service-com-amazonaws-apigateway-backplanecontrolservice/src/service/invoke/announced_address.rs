// SPDX-License-Identifier: CC0-1.0

//! The invoke address an artifact of a deployed stage states: the address an artifact a
//! caller downloads — an exported OpenAPI definition, a generated client SDK — names as the
//! endpoint to call the stage at.
//!
//! AWS serves a deployed stage at `{rest-api-id}.execute-api.{region}.amazonaws.com`
//! ("clients can invoke your API with the default
//! https://{api_id}.execute-api.{region}.amazonaws.com endpoint",
//! `RestApi$disableExecuteApiEndpoint`). A client on the machine this emulator runs on
//! resolves that name nowhere: it reached the emulator's own endpoint, and what it can call
//! the stage at is that same endpoint — which serves every service's surface at one address,
//! so the api travels in the PATH, behind the reserved prefix this data plane claims
//! (`/_aws/execute-api/{api-id}/{stage}/{resource-path}`, the prefixed path-style addressing
//! `super::resolve` reads).
//!
//! ONE reading of the address this emulator SERVES a stage at, for every artifact that has to
//! state one: the endpoint the request reached ([`announced_invoke_address`]), and the api's own
//! `execute-api` host ([`execute_api_host`]) only for a client that addressed one of AWS's own
//! hosts. An address a caller cannot reach is an artifact that points every client built from it
//! away from the emulated API, which is why it follows the request. This data plane claims BOTH
//! addressings — host-style on the api's own `execute-api` host as well as the prefixed
//! path-style above — so either address reaches the stage.
//!
//! WHAT each artifact states of it follows what the artifact's READER does with the value, and
//! the two forms are [`AnnouncedInvokeAddress`]'s own:
//!
//! * an artifact whose reader APPENDS the rest of the invoke path to the value — the endpoint a
//!   generated client SDK is bound to, and the ONE Server Object url of an exported 3.0
//!   definition, which is "a URL to the target host" with the document's own `{basePath}`
//!   variable under it — states the whole of it, the path that names the api on that address
//!   included ([`AnnouncedInvokeAddress::invoke_url`],
//!   [`AnnouncedInvokeAddress::templated_invoke_url`], which `crate::ops::get_export` composes
//!   that member with). So a definition identifies the api it describes, and a reader that
//!   appends one base path to the url reaches this api's stage;
//! * an artifact whose member carries a bare AUTHORITY and nothing else — an exported 2.0
//!   definition's `host`, which "MUST be the host only and does not include the scheme nor
//!   sub-paths", beside that document's own `basePath` — states [`AnnouncedInvokeAddress::host`]
//!   alone, because the member cannot carry a path at all. The invoke path a reader then writes
//!   under such an address is `/{stage}/{resource-path}`, which this data plane resolves by the
//!   STAGE the path names on the emulator's own endpoint (`super::resolve`) and host-style on
//!   the api's own `execute-api` host, where the api travels in the leading label.
//!
//! So the two dialects of one export name the same served authority and each carries as much of
//! the address under it as its own member can hold; the contents of an exported definition are
//! recorded behavior, the model documenting only that the payload IS the definition.

use super::{EMULATOR_PATH_NAMESPACE, EXECUTE_API_LABEL};

/// The address a stage of an api is announced at: the HOST a client dials, and the path
/// prefix that names the api on that host ahead of the stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnouncedInvokeAddress {
    /// The host a client dials — "the host (name or ip) serving the API … It MAY include a
    /// port", which is what a 2.0 document's `host` states.
    pub host: String,
    /// The path that names the api ahead of the stage segment, with a leading `/` and no
    /// trailing one. Empty on the api's own `execute-api` host, whose whole path space is one
    /// api's invoke path, and `/_aws/execute-api/{api-id}` on the emulator's own endpoint,
    /// which serves every service's surface at one address and so carries the api in the
    /// path.
    pub path_prefix: String,
}

impl AnnouncedInvokeAddress {
    /// The invoke URL of `stage_name`: the host, the api's own prefix and the stage, which is
    /// the URL a generated client calls.
    #[must_use]
    pub fn invoke_url(&self, scheme: &str, stage_name: &str) -> String {
        self.templated_invoke_url(scheme, stage_name)
    }

    /// The invoke URL of this address with `template` standing in for the stage segment.
    ///
    /// Whatever names the api on this address — the host's leading DNS label on the api's own
    /// endpoint, the reserved path prefix on the emulator's own — stands ahead of the
    /// variable, so the URL addresses this api's data plane whatever its stages are called.
    ///
    /// What an exported 3.0 definition's ONE Server Object states is such a value
    /// (`crate::ops::get_export::server_object`): the member is "a URL to the target host"
    /// rather than an authority, and the document's own base-path variable is what a reader
    /// substitutes into it — so the url names the api it describes and resolves to the stage's
    /// own invoke URL. The 2.0 dialect's `host` carries [`Self::host`] alone, that member being
    /// the host only; the two therefore name the same authority.
    #[must_use]
    pub fn templated_invoke_url(&self, scheme: &str, template: &str) -> String {
        format!("{scheme}://{}{}/{template}", self.host, self.path_prefix)
    }
}

/// The address this emulator announces for `api_id` to a client that DIALS it, for the
/// request these `parts` came from:
///
/// * a request that addressed the EMULATOR'S OWN endpoint comes from a client that resolves
///   nothing else, so the stage is announced on that same endpoint with the api behind the
///   reserved data-plane prefix;
/// * a request on an emulator that IS served on a port, but addressed to some service's own
///   host, is announced that port — the one address this process answers on — so an artifact
///   produced through an in-process call of another service names an address its caller can
///   reach too;
/// * a request that addressed a service's host on an emulator served on no port at all comes
///   from a client that resolves AWS's own hosts, so the stage is announced on the api's own
///   `execute-api` host ([`execute_api_host`]), which this data plane claims host-style.
///
/// Which host is the emulator's own and which names a service is the tree's one reading of
/// that question (`service_common::data_plane_addressing`), so nothing here is a second rule
/// for it.
#[must_use]
pub fn announced_invoke_address(
    api_id: &str,
    region: &str,
    parts: &::http::request::Parts,
    served_base: &str,
) -> AnnouncedInvokeAddress {
    let emulator_authority = reached_emulator_endpoint(parts).or_else(|| {
        ::service_common::data_plane_addressing::served_endpoint_authority(served_base)
    });
    match emulator_authority {
        Some(host) => AnnouncedInvokeAddress {
            host,
            path_prefix: format!("/{EMULATOR_PATH_NAMESPACE}/{EXECUTE_API_LABEL}/{api_id}"),
        },
        None => AnnouncedInvokeAddress {
            host: execute_api_host(api_id, region),
            path_prefix: String::new(),
        },
    }
}

/// The default invoke host of `api_id` in `region`:
/// `{api-id}.execute-api.{region}.amazonaws.com`, from
/// `RestApi$disableExecuteApiEndpoint`. Built from the same label the data plane claims a
/// request on ([`EXECUTE_API_LABEL`]), so the host announced to a client that resolves AWS's
/// own hosts is the host this service answers for.
#[must_use]
pub fn execute_api_host(api_id: &str, region: &str) -> String {
    format!("{api_id}.{EXECUTE_API_LABEL}.{region}.amazonaws.com")
}

/// The EMULATOR'S OWN endpoint this request reached, or `None` for a request whose host
/// names a service — which is a client that resolves AWS's own hosts.
///
/// The tree's one reading of the question for the request PARTS a handler holds
/// (`service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`), which reads
/// every place a request carries the address it was dialled at: the address a forwarding front
/// end STATES the client dialled — the only statement of it that survives a hop, because such a
/// front end replaces the `Host` the client wrote with its own upstream — and then the `Host`
/// header and the authority of an absolute-form URI. An artifact must advertise the address the
/// CLIENT dialled rather than the socket this process happens to be reached on behind a front
/// end, or every client built from it dials a port nothing answers.
fn reached_emulator_endpoint(parts: &::http::request::Parts) -> Option<String> {
    ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scheme a stage is invoked over; the handlers pass their own constant.
    const SCHEME: &str = "https";

    fn parts(host: &str, uri: &str) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("GET").uri(uri);
        if !host.is_empty() {
            builder = builder.header(::http::header::HOST, host);
        }
        builder
            .body(())
            .expect("the test request is well formed")
            .into_parts()
            .0
    }

    #[test]
    fn a_stage_is_announced_at_the_address_the_request_reached() {
        // The rows span what the reading generalises over: the emulator's own endpoint as a
        // loopback literal with a port, as a loopback NAME with another port and as a
        // bracketed IPv6 literal, a request that carries its endpoint on an absolute-form
        // URI rather than in a header, and a client that resolves AWS's own hosts (this
        // service's control-plane host) on an emulator served on a port and on one served on
        // no port at all.
        let unserved = ::smithy_server_runtime::UNSERVED_URL_BASE;
        let relative = "/restapis/abc1230000/stages/live/exports/swagger";
        let cases: &[(&str, &str, &str, &str, &str, &str)] = &[
            (
                "the emulator's own loopback endpoint",
                "127.0.0.1:39461",
                relative,
                unserved,
                "127.0.0.1:39461",
                "/_aws/execute-api/abc1230000",
            ),
            (
                "the same endpoint by its loopback name on another port",
                "localhost:9297",
                relative,
                unserved,
                "localhost:9297",
                "/_aws/execute-api/abc1230000",
            ),
            (
                "a bracketed IPv6 endpoint",
                "[::1]:9297",
                relative,
                unserved,
                "[::1]:9297",
                "/_aws/execute-api/abc1230000",
            ),
            (
                "an endpoint carried on an absolute-form URI rather than in a header",
                "",
                "https://127.0.0.1:39461/restapis/abc1230000/stages/live/exports/swagger",
                unserved,
                "127.0.0.1:39461",
                "/_aws/execute-api/abc1230000",
            ),
            (
                "a client that resolves AWS's own hosts, on an emulator served on a port",
                "apigateway.us-west-2.amazonaws.com",
                relative,
                "https://127.0.0.1:39461",
                "127.0.0.1:39461",
                "/_aws/execute-api/abc1230000",
            ),
            (
                "a client that resolves AWS's own hosts, on an emulator served on no port",
                "apigateway.us-west-2.amazonaws.com",
                relative,
                unserved,
                "abc1230000.execute-api.us-west-2.amazonaws.com",
                "",
            ),
        ];
        for (case, host, uri, served_base, expected_host, expected_prefix) in cases {
            let address = announced_invoke_address(
                "abc1230000",
                "us-west-2",
                &parts(host, uri),
                served_base,
            );
            assert_eq!(
                address.host, *expected_host,
                "case {case:?}: expected the host {expected_host:?}, got {:?}",
                address.host
            );
            assert_eq!(
                address.path_prefix, *expected_prefix,
                "case {case:?}: expected the api's path prefix {expected_prefix:?}, got {:?}",
                address.path_prefix
            );
            let invoke_url = address.invoke_url(SCHEME, "live");
            assert_eq!(
                invoke_url,
                format!("{SCHEME}://{expected_host}{expected_prefix}/live"),
                "case {case:?}: expected the stage's invoke URL, got {invoke_url:?}"
            );
            let templated = address.templated_invoke_url(SCHEME, "{basePath}");
            assert_eq!(
                templated,
                format!("{SCHEME}://{expected_host}{expected_prefix}/{{basePath}}"),
                "case {case:?}: expected the templated server URL, got {templated:?}"
            );
            // What an exported 3.0 definition's Server Object carries is that templated URL, so
            // nothing but the document's own base-path variable stands under whatever names the
            // api on the announced address: a reader that appends one base path to it reaches
            // the stage.
            let under_the_api = templated
                .strip_prefix(&format!("{SCHEME}://{expected_host}{expected_prefix}"))
                .unwrap_or_default();
            assert_eq!(
                under_the_api, "/{basePath}",
                "case {case:?}: expected nothing but the base path under the api's own address, \
                 got {under_the_api:?}"
            );
            // And the 2.0 dialect's `host` is that same address's authority, which carries no
            // path at all — the two dialects name one authority.
            assert!(
                !address.host.contains('/'),
                "case {case:?}: expected a bare authority as the announced host, got {:?}",
                address.host
            );
        }
    }

    /// One row of the table below: the case, the fields a forwarding front end wrote, and the
    /// host an artifact is then announced at.
    struct Forwarded {
        case: &'static str,
        stated: &'static [(&'static str, &'static str)],
        announced: &'static str,
    }

    /// RULE: the address announced is the one the CLIENT dialled, which behind a forwarding
    /// front end is the address that front end states rather than the upstream socket it
    /// re-addressed the request to.
    #[test]
    fn a_forwarded_request_is_announced_the_address_the_client_dialled() {
        use ::service_common::data_plane_addressing as addressing;

        // The rows span what the reading generalises over: a front end that states the whole
        // authority, one that states the host and the port separately, a chain of them (whose
        // head is the client's own address), and one pointed at a service's own host — which is
        // no endpoint of this emulator's, so the reading falls through to the address the
        // request states for itself, the upstream socket it arrived on.
        let rows: &[Forwarded] = &[
            Forwarded {
                case: "a front end that states the authority",
                stated: &[(addressing::FORWARDED_HOST_HEADER, "127.0.0.1:41299")],
                announced: "127.0.0.1:41299",
            },
            Forwarded {
                case: "a front end that states the host and the port apart",
                stated: &[
                    (addressing::FORWARDED_HOST_HEADER, "localhost"),
                    (addressing::FORWARDED_PORT_HEADER, "8443"),
                ],
                announced: "localhost:8443",
            },
            Forwarded {
                case: "a chain of front ends, whose head is the client's own address",
                stated: &[(
                    addressing::FORWARDED_HOST_HEADER,
                    "127.0.0.1:41299, 10.0.0.7:8443",
                )],
                announced: "127.0.0.1:41299",
            },
            Forwarded {
                case: "a front end pointed at a service's own host",
                stated: &[(
                    addressing::FORWARDED_HOST_HEADER,
                    "apigateway.us-west-2.amazonaws.com",
                )],
                announced: "127.0.0.1:39697",
            },
        ];
        for row in rows {
            let mut builder = ::http::Request::builder()
                .method("GET")
                .uri("/restapis/abc1230000/stages/live/exports/oas30")
                // The upstream socket the front end re-addressed the request to, which is
                // never what the client dialled.
                .header(::http::header::HOST, "127.0.0.1:39697");
            for (name, value) in row.stated {
                builder = builder.header(*name, *value);
            }
            let parts = builder
                .body(())
                .expect("the test request is well formed")
                .into_parts()
                .0;
            let address = announced_invoke_address(
                "abc1230000",
                "us-west-2",
                &parts,
                ::smithy_server_runtime::UNSERVED_URL_BASE,
            );
            assert_eq!(
                address.host, row.announced,
                "case {:?}: expected the host the client dialled {:?}, got {:?}",
                row.case, row.announced, address.host
            );
        }
    }
}
