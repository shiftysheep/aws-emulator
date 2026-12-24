// SPDX-License-Identifier: CC0-1.0

//! The stages this API's front door takes BEFORE the operation a request names is dispatched:
//! WHO is calling, and WHICH resource the call is authorized against.
//!
//! # Who is calling
//!
//! Network Manager is reached through a REST front door that verifies the credentials a
//! request carries before anything reads what the call says, and a caller it cannot verify —
//! one that is unsigned, that carries a malformed `Authorization` header, or that presents
//! credentials this emulator does not hold — is refused there, with that layer's own answer
//! and never with one of this service's modelled errors:
//!
//! * HTTP 401;
//! * the one fixed sentence `Unauthorized`, under a LOWERCASE `message` member, and nothing
//!   else in the body — this service's own modelled errors (`ValidationException`,
//!   `ResourceNotFoundException`, `AccessDeniedException`) state theirs under `Message`, so
//!   which member carries the sentence is part of what tells a client which layer answered;
//! * the wire error code `UnauthorizedException` in `x-amzn-errortype`, the header `restJson1`
//!   resolves an error shape from — a shape this model declares nowhere
//!   (`smithy_query(query="shape",shape="UnauthorizedException")` reports none), because the
//!   layer that states the refusal publishes no error shape for a client to resolve.
//!
//! # Which resource the call is authorized against
//!
//! The NETWORK SCOPE surface is published behind a door that authorizes per RESOURCE: it
//! resolves the scope a request addresses from the id in the path before it dispatches
//! anything, and a value that is not an id of a network scope at all names no scope to
//! authorize the caller against — so the call is refused there, with the same 401 answer
//! ([`names_no_network_scope`]).
//!
//! That stage is visible on this surface because `NetworkScopeId` is the one addressed
//! identifier of it whose FORM the model states nothing about: it carries a length and the
//! all-permissive `^[\s\S]*$` (`smithy_query(query="shape",shape="NetworkScopeId")`) — the
//! absence of a constraint, not a statement that every string names a scope — so nothing
//! refuses a value of the wrong form ahead of the handler and the door's own reading is what
//! answers. Where the model DOES publish an id pattern — `SseConnectId`, `ContextStoreId`,
//! `CoreNetworkId`, `AttachmentId` — a value outside it is refused by the modelled constraint
//! walk in the `400 ValidationException` envelope, which is what this service's recordings
//! show for those (`tests/all/global_network_lifecycle/sse_connects.rs`), and no request on
//! them reaches this stage. Either way this service answers a value that is not an identifier
//! of the kind it addresses WITHOUT resolving a resource for it; which refusal it answers with
//! is what the two surfaces differ on, and each is the one its own recordings state.
//!
//! What the recordings state for THIS surface: the same operation, on the same account, in the
//! same fixture pair, is answered the modelled `404 ResourceNotFoundException` for the scope id
//! `network-scope-0123456789abcdef0` and this door's `401` for `network-scope-0123456789abcdefg`
//! — the same length and the same prefix, differing only in a digit the hex alphabet of every
//! id this service mints excludes. Nothing else about the two requests differs, and a replay of
//! the recorded step reaches a handler (so the authentication layer, which this door also
//! states the refusal for, is not what answered it).
//!
//! A scope id that IS of the right form passes untouched, whether or not it names a stored
//! scope: the resource it names is resolved behind the door, which answers the modelled
//! `404 ResourceNotFoundException` naming the kind and the id for one the account does not
//! hold. Nothing here reads the store: that a scope is NAMED is all this stage decides.
//!
//! # Where the rules live
//!
//! In [`::service_common::front_door`], as the one statement of each for every service reached
//! through such a door: the status, the code, the sentence, the definition wrapper that renders
//! the authentication verdict and the pre-dispatch operation that answers the resource one are
//! that module's (`UNAUTHORIZED_*`, `unauthorized_response`, `UnauthorizedDefinition`,
//! `UnauthorizedTarget`). This module only reads THIS endpoint's own requests and names the
//! wrappers for this crate.
//!
//! The emulator verifies every request's signature centrally, and a service never checks one
//! itself: the authentication layer refuses the caller before any handler runs and hands the
//! service ONE structural refusal to word (the framework's `ProtocolError::Unauthenticated`).
//! The only seam handed that refusal is the service's own definition, where `refusal_response`
//! renders it. This service's answer is not a modelled shape and not a 403, so it is rendered
//! by that shared wrapper: the status and the envelope are part of what the front door states,
//! and the wording seam alone cannot replace them.
//!
//! Nothing here reads a credential, a secret, a request body or any state.

/// This service's model-derived half, with the authentication layer's refusal stated as the
/// front door states it (see the module docs) — the shared wrapper, under the name this crate
/// wires it in by.
pub(super) type FrontDoorDefinition<D> = ::service_common::front_door::UnauthorizedDefinition<D>;

/// The first path segment every route addressed at a network scope is published under:
/// `/network-scopes`, `/network-scopes/{NetworkScopeId}` and the two principal routes beneath
/// it (`smithy_query(query="operation",operation="CreateNetworkScope,GetNetworkScope,UpdateNetworkScope,DeleteNetworkScope,ListNetworkScopePrincipals,AssociateNetworkScopePrincipal,DisassociateNetworkScopePrincipal")`).
const NETWORK_SCOPES_SEGMENT: &str = "network-scopes";

/// The network scope id a request's path ADDRESSES, or `None` for a path that addresses no
/// scope — the collection itself (`POST /network-scopes`, `GET /network-scopes`), or any route
/// of another surface.
///
/// The segment is percent-decoded, since the label's value is what the layer resolves and the
/// path carries it encoded (`::smithy_server_runtime::percent_decode`, the one decoder the
/// framework hands every label through).
fn addressed_network_scope(uri: &str) -> Option<String> {
    let path = ::service_common::request_path(uri);
    let mut segments = path.trim_matches('/').split('/');
    match (segments.next(), segments.next()) {
        (Some(NETWORK_SCOPES_SEGMENT), Some(id)) if !id.is_empty() => {
            Some(::smithy_server_runtime::percent_decode(id))
        }
        _ => None,
    }
}

/// Whether the front door has NO network scope to authorize this call against: the path
/// addresses a scope, and the value addressing it is not an id of one
/// ([`crate::state::is_network_scope_id`]).
///
/// False for every request that addresses no scope at all, and for every scope id of the right
/// form whether or not a scope is stored under it — see the module docs.
pub(super) fn names_no_network_scope(uri: &str) -> bool {
    addressed_network_scope(uri)
        .is_some_and(|addressed| !crate::state::is_network_scope_id(&addressed))
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::std::sync::Arc;

    use ::serde_json::{json, Value};
    use ::smithy_server_runtime::MultiServiceRouter;

    /// The endpoint host, which is what routes a request to this service (`can_handle`
    /// resolves the signing name `networkmanager` from it).
    const HOST: &str = "networkmanager.us-west-2.amazonaws.com";

    /// The front door's refusal of a caller it has nothing to authorize: the status, the wire
    /// code in the header a client resolves an error from, and the one fixed sentence under
    /// the LOWERCASE member the layer writes it under
    /// (`::service_common::front_door::UNAUTHORIZED_*`).
    const UNAUTHORIZED: (u16, &str, &str) = (401, "UnauthorizedException", "Unauthorized");

    /// This service behind the production dispatch, with the emulator's request
    /// authentication off (these rows are about what the request NAMES, not who sent it) or
    /// on (the row that is about the caller).
    fn router(authenticating: bool) -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(authenticating);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// One call through the router: the status, the `x-amzn-errortype` header and the parsed
    /// body.
    async fn call(
        router: &MultiServiceRouter,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (u16, String, Value) {
        let payload = body.map_or_else(Vec::new, |value| {
            ::serde_json::to_vec(&value).expect("the request body must serialize")
        });
        let request = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", HOST)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("the request must build");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, error_type, parsed)
    }

    /// Every request the network-scope surface serves, as (case, method, uri, body) over the
    /// scope id `scope` — one per operation addressed at a scope.
    fn surface_calls(scope: &str) -> Vec<(String, &'static str, String, Option<Value>)> {
        vec![
            (
                format!("GetNetworkScope({scope})"),
                "GET",
                format!("/network-scopes/{scope}"),
                None,
            ),
            (
                format!("UpdateNetworkScope({scope})"),
                "PATCH",
                format!("/network-scopes/{scope}"),
                Some(json!({ "Name": "renamed" })),
            ),
            (
                format!("DeleteNetworkScope({scope})"),
                "DELETE",
                format!("/network-scopes/{scope}"),
                None,
            ),
            (
                format!("ListNetworkScopePrincipals({scope})"),
                "GET",
                format!("/network-scopes/{scope}/principals"),
                None,
            ),
            (
                format!("ListNetworkScopePrincipals({scope}) with a page size"),
                "GET",
                format!("/network-scopes/{scope}/principals?maxResults=10"),
                None,
            ),
            (
                format!("AssociateNetworkScopePrincipal({scope})"),
                "POST",
                format!("/network-scopes/{scope}/principals"),
                Some(json!({ "Principal": "210987654321" })),
            ),
            (
                format!("DisassociateNetworkScopePrincipal({scope})"),
                "DELETE",
                format!("/network-scopes/{scope}/principals/210987654321"),
                None,
            ),
        ]
    }

    /// Create a network scope through the surface and answer its minted id.
    async fn create_scope(router: &MultiServiceRouter) -> String {
        let (status, _, body) = call(
            router,
            "POST",
            "/network-scopes",
            Some(json!({
                "Name": "front-door",
                "AccessMode": "ACCOUNTS",
                "NetworkScopeRegions": ["us-west-2"],
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"CreateNetworkScope\": expected 200, got {status} with {body}"
        );
        body["NetworkScope"]["NetworkScopeId"]
            .as_str()
            .unwrap_or_else(|| panic!("case \"CreateNetworkScope\": no id in {body}"))
            .to_string()
    }

    /// RULE: the door refuses a request addressing a network scope by a value that is not an
    /// id of one with its own 401, ahead of every operation of the surface — while an id of
    /// that form that names no stored scope reaches the operation and is answered the modelled
    /// 404 naming the kind and the id.
    ///
    /// The rows differ along the operation addressed (seven calls: a read, an update, a
    /// delete, the principal listing with and without a page size, and the two principal
    /// writes) and along WHY the value is not an id (the hex alphabet, a missing prefix,
    /// another kind's id). The control rows carry an id of the right form that names nothing,
    /// at both ends of the width the service's ids are drawn over.
    #[tokio::test]
    async fn a_scope_addressed_by_no_id_of_that_kind_is_refused_by_the_front_door() {
        let router = router(false);
        let stored = create_scope(&router).await;
        let (expected_status, expected_code, expected_message) = UNAUTHORIZED;

        for not_an_id in [
            "network-scope-0123456789abcdefg",
            "0123456789abcdef0",
            "core-network-0123456789abcdef0",
            "network-scope-",
            "not-a-network-scope-id",
        ] {
            for (case, method, uri, body) in surface_calls(not_an_id) {
                let (status, code, answer) = call(&router, method, &uri, body).await;
                assert_eq!(
                    (status, code.as_str()),
                    (expected_status, expected_code),
                    "case {case:?}: expected {expected_status} {expected_code}, got {status} \
                     {code:?} with {answer}"
                );
                assert_eq!(
                    answer,
                    json!({ "message": expected_message }),
                    "case {case:?}: the refusal states the layer's one sentence and nothing \
                     else, got {answer}"
                );
            }
        }

        // The control: an id of the form this service mints that names no stored scope is a
        // question for the operation behind the door, answered as the model declares.
        for absent in [
            "network-scope-0123456789abcdef0",
            "network-scope-0a1b2c3d",
        ] {
            for (case, method, uri, body) in surface_calls(absent) {
                let (status, code, answer) = call(&router, method, &uri, body).await;
                assert_eq!(
                    (status, code.as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: expected 404 ResourceNotFoundException, got {status} \
                     {code:?} with {answer}"
                );
                assert_eq!(
                    (
                        answer["Message"].as_str(),
                        answer["ResourceId"].as_str(),
                        answer["ResourceType"].as_str()
                    ),
                    (
                        Some(format!("Network scope {absent} not found.").as_str()),
                        Some(absent),
                        Some(crate::state::NETWORK_SCOPE_KIND)
                    ),
                    "case {case:?}: the refusal must name the scope it is about, got {answer}"
                );
            }
        }

        // Nothing any refused request asked for ran: the scope created above is still read
        // back, still carries the name the create stored, and no principal was admitted to it.
        let (status, _, read) = call(&router, "GET", &format!("/network-scopes/{stored}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case \"the stored scope after the refusals\": expected 200, got {status} with \
             {read}"
        );
        assert_eq!(
            read["NetworkScope"]["Name"].as_str(),
            Some("front-door"),
            "case \"the stored scope after the refusals\": expected the stored name, got {read}"
        );
    }

    /// RULE: the stage ahead of the resource one is WHO is calling — a caller the emulator's
    /// authentication layer cannot verify is refused by the front door with the same 401
    /// envelope, whatever operation the request names and whatever it carries, and reaches no
    /// handler.
    ///
    /// The rows differ along the operation named (a create, a read of a stored resource, a
    /// listing, a delete, and a call whose scope id the door itself would refuse), which is
    /// what shows the verdict is about the caller rather than about the request.
    #[tokio::test]
    async fn a_caller_the_authentication_layer_cannot_verify_is_refused_by_the_front_door() {
        let authenticating = router(true);
        let (expected_status, expected_code, expected_message) = UNAUTHORIZED;
        let scope = "network-scope-0123456789abcdef0";

        for (case, method, uri, body) in [
            (
                "an unsigned create",
                "POST",
                "/network-scopes".to_string(),
                Some(json!({
                    "Name": "unsigned",
                    "AccessMode": "ACCOUNTS",
                    "NetworkScopeRegions": ["us-west-2"],
                })),
            ),
            (
                "an unsigned read",
                "GET",
                format!("/network-scopes/{scope}"),
                None,
            ),
            (
                "an unsigned listing",
                "GET",
                "/network-scopes".to_string(),
                None,
            ),
            (
                "an unsigned delete",
                "DELETE",
                format!("/network-scopes/{scope}"),
                None,
            ),
            (
                "an unsigned call whose scope id is no id of that kind",
                "DELETE",
                format!("/network-scopes/{scope}-not-hex/principals/210987654321"),
                None,
            ),
        ] {
            let (status, code, answer) = call(&authenticating, method, &uri, body).await;
            assert_eq!(
                (status, code.as_str()),
                (expected_status, expected_code),
                "case {case:?}: expected {expected_status} {expected_code}, got {status} \
                 {code:?} with {answer}"
            );
            assert_eq!(
                answer,
                json!({ "message": expected_message }),
                "case {case:?}: the refusal states the layer's one sentence and nothing else, \
                 got {answer}"
            );
        }

        // No refused request reached a handler: the same endpoint, reached with the
        // authentication layer out of the way, holds no scope at all.
        let open = router(false);
        let (status, _, listed) = call(&open, "GET", "/network-scopes", None).await;
        assert_eq!(
            status, 200,
            "case \"the listing after the refusals\": expected 200, got {status} with {listed}"
        );
        assert_eq!(
            listed["NetworkScopes"],
            json!([]),
            "case \"the listing after the refusals\": the refused create stored nothing, got \
             {listed}"
        );
    }

    /// RULE: the door reads the scope a request addresses off the path and has none to
    /// authorize the call against exactly when that value is not an id of a network scope;
    /// a path addressing no scope, and a well-formed id naming nothing, both pass.
    ///
    /// The rows differ along the operation addressed (a read, an update, a delete, the
    /// principal listing, the two principal writes, the collection routes and another
    /// surface's routes), along WHY a value is not an id (the alphabet, the prefix, another
    /// kind's id, an ARN, an empty-ish value), along the width of the hex a well-formed id
    /// carries, and along the form the URI arrived in.
    #[test]
    fn the_door_names_a_scope_exactly_when_the_path_addresses_one_by_an_id_of_that_kind() {
        let minted = "network-scope-0123456789abcdef0";
        for (case, uri, names_none) in [
            (
                "GetNetworkScope on a minted id",
                format!("/network-scopes/{minted}"),
                false,
            ),
            (
                "ListNetworkScopePrincipals on a minted id",
                format!("/network-scopes/{minted}/principals"),
                false,
            ),
            (
                "DisassociateNetworkScopePrincipal on a minted id",
                format!("/network-scopes/{minted}/principals/123456789012"),
                false,
            ),
            (
                "AssociateNetworkScopePrincipal on the narrowest id the service mints",
                "/network-scopes/network-scope-0a1b2c3d/principals".to_string(),
                false,
            ),
            (
                "UpdateNetworkScope on an absolute-form target",
                format!("https://networkmanager.us-west-2.amazonaws.com/network-scopes/{minted}"),
                false,
            ),
            (
                "CreateNetworkScope, which addresses no scope",
                "/network-scopes".to_string(),
                false,
            ),
            (
                "ListNetworkScopes with a query string, which addresses no scope",
                "/network-scopes?maxResults=10".to_string(),
                false,
            ),
            (
                "another surface's route",
                "/global-networks/global-network-0123456789abcdef0/sites".to_string(),
                false,
            ),
            (
                "a scope id carrying a digit outside the hex alphabet",
                "/network-scopes/network-scope-0123456789abcdefg/principals".to_string(),
                true,
            ),
            (
                "a scope id with no prefix at all",
                "/network-scopes/0123456789abcdef0".to_string(),
                true,
            ),
            (
                "another kind's id",
                "/network-scopes/core-network-0123456789abcdef0".to_string(),
                true,
            ),
            (
                "an ARN where the id belongs",
                format!(
                    "/network-scopes/arn%3Aaws%3Anetworkmanager%3A%3A123456789012%3A\
                     network-scope%2F{minted}"
                ),
                true,
            ),
            (
                "a scope id of the prefix alone",
                "/network-scopes/network-scope-/principals".to_string(),
                true,
            ),
            (
                "a blank segment where the id belongs",
                "/network-scopes/%20/principals".to_string(),
                true,
            ),
        ] {
            let actual = names_no_network_scope(&uri);
            assert_eq!(
                actual, names_none,
                "case {case:?}: expected the door to have no scope to authorize against = \
                 {names_none}, got {actual} for {uri:?}"
            );
        }
    }
}
