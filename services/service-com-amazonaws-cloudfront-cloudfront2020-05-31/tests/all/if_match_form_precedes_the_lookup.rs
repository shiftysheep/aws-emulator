// SPDX-License-Identifier: CC0-1.0

//! WHEN an `If-Match` header is read, relative to the resource the request addresses, end to
//! end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE: the FORM of an `If-Match` header is a property of the HEADER the request carried and
//! of nothing else — no version of any resource could make a value that is no version token
//! valid — so a conditional call of a route whose recorded contract judges the header first
//! answers it BEFORE it resolves the resource the path addresses: `InvalidIfMatchVersion`
//! (HTTP 400) under the one sentence this service states that condition with, whatever the
//! store holds for that identifier. A header that
//! CAN name a version is the other way round: the identifier is resolved first, so one no
//! stored resource answers to is that resource reported absent (HTTP 404), and only a request
//! that gets past both reaches the comparison against the stored version.
//!
//! Which is what a caller needs the two refusals to tell apart: "re-read the ETag and retry"
//! and "the resource is gone" are different recoveries, and a request whose header no version
//! could make usable has to be told about the header.
//!
//! WHERE each ordering holds is each operation's own recorded contract, and this suite states
//! it per route rather than assuming one ordering for the service: every route below answers a
//! header that names no version on the HEADER, and what each answers a header that CAN name a
//! version is that route's own — six of them resolve the identifier and report the resource
//! absent, while the connection function's PUBLISH weighs the token against the version that
//! resource stands at, and a function the store holds nothing for stands at no version, so its
//! refusal is about the version too (`InvalidIfMatchVersion`, HTTP 400).
//!
//! The rows span what the rule generalises over: seven operations over seven different resource
//! kinds (an Anycast static IP list, a connection function, a distribution tenant, a public key,
//! a response headers policy, a continuous deployment policy and a trust store), three HTTP
//! methods, identifiers drawn from both of this service's mints (the namespace-labelled form, the
//! entity-identifier alphabet and the UUID its policy kinds are keyed in), and the shapes "no
//! version token" takes on the wire — an empty header, a bare
//! word, the token alphabet in lower case, a token too short and one too long, a quoted and a
//! weak value, and the `*` HTTP itself uses for "any version", which CloudFront's own version
//! namespace has no value for. Each row is driven against an identifier of that kind's own
//! readable form that the store holds nothing under, so a refusal on the header can be told
//! apart from a refusal on the identifier — and the control row of every operation, the same
//! request under a header that IS a version token, is that route's own answer for an identifier
//! the store holds nothing under.
//!
//! The MISSING half of "missing or not valid" is the same statement about the same header, so it
//! is answered the same way and equally early — on the routes whose model leaves `If-Match`
//! optional, which are the ones a request carrying no header at all reaches
//! (`smithy_query(query="operation",operation="DeletePublicKey,DeleteResponseHeadersPolicy,\
//! DeleteContinuousDeploymentPolicy")` — `IfMatch` is bound to the header with no `@required`).
//! A route that requires the member never reaches its handler without one, which is
//! [`crate::absent_required_header`]'s rule rather than this suite's.
//!
//! RULE, the other half: a header that CAN name a version leaves the answer to the route's own
//! contract for an identifier the store holds nothing under — the resource reported absent on
//! the six routes that resolve it first, and the version reported not valid for the resource on
//! the connection function's publish, which weighs the token against that resource's version.
//!
//! The other half of each operation's contract — the resource that EXISTS, answered on the
//! comparison with its stored version — is each operation's own suite:
//! [`crate::anycast_ip_list_update`], [`crate::connection_function_publish`] and
//! [`crate::distribution_tenant_update`], whose writers this suite drives rather than growing
//! a copy of them.

use smithy_server_runtime::MultiServiceRouter;

use crate::anycast_ip_list_update::update_anycast_ip_list;
use crate::connection_function_publish::publish_connection_function;
use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::distribution_tenant_update::{update_tenant, update_xml};

/// The sentence `InvalidIfMatchVersion` carries, spelled out here rather than taken from the
/// crate, so a reworded refusal fails this suite.
const INVALID_IF_MATCH_SENTENCE: &str = "The If-Match version is missing or not valid for the resource.";

/// The code the operations of this service's NEWER surfaces model for an entity they cannot
/// find (`smithy_query(query="operation",operation="UpdateAnycastIpList,\
/// PublishConnectionFunction,UpdateDistributionTenant,DeleteTrustStore")` — `EntityNotFound`,
/// HTTP 404). The older surfaces each model a per-resource code instead, which is why
/// [`Route::under_a_readable_token`] names one per route rather than one for the service.
const NOT_FOUND_CODE: &str = "EntityNotFound";

/// The code every route answers a header that names no version with, and the one the
/// connection function's publish answers an id the store holds nothing under with too
/// (`smithy_query(query="operation",operation="PublishConnectionFunction")` —
/// `InvalidIfMatchVersion`, HTTP 400).
const INVALID_IF_MATCH_CODE: &str = "InvalidIfMatchVersion";

/// A value that IS a version token of the shape this service writes one in (`E` followed by
/// 13 characters of the identifier alphabet), so what the row below shows is the identifier
/// being resolved rather than the header being refused.
const READABLE_TOKEN: &str = "E1A2B3C4D5E6F7";

/// One conditional operation this suite drives, each on a resource kind of its own.
#[derive(Debug, Clone, Copy)]
enum Route {
    /// `PUT /2020-05-31/anycast-ip-list/{Id}`.
    AnycastIpListUpdate,
    /// `POST /2020-05-31/connection-function/{Id}/publish`.
    ConnectionFunctionPublish,
    /// `PUT /2020-05-31/distribution-tenant/{Id}`.
    DistributionTenantUpdate,
    /// `DELETE /2020-05-31/public-key/{Id}`.
    PublicKeyDelete,
    /// `DELETE /2020-05-31/response-headers-policy/{Id}`.
    ResponseHeadersPolicyDelete,
    /// `DELETE /2020-05-31/continuous-deployment-policy/{Id}`.
    ContinuousDeploymentPolicyDelete,
    /// `DELETE /2020-05-31/trust-store/{Id}`.
    TrustStoreDelete,
}

impl Route {
    /// An identifier written in the form this route CAN read that the store holds nothing
    /// under: the namespace-labelled form an Anycast IP list, a distribution tenant and a trust
    /// store are addressed in, a connection function id inside the length its member declares,
    /// the letter mint a public key is issued from, and the UUID mint the policy kinds are keyed
    /// in.
    fn readable_unknown_id(self) -> &'static str {
        match self {
            Route::AnycastIpListUpdate => "ipl-7f3c1a9b2d4e6f80",
            Route::ConnectionFunctionPublish => "cf-probe-if-match-order",
            Route::DistributionTenantUpdate => "dt_probeIfMatchOrder",
            // A public key is addressed by an identifier of the LETTER mint, written under this
            // kind's own letter over a body of the issued width.
            Route::PublicKeyDelete => "K2JCJMDEHXQW5F",
            // A response headers policy and a continuous deployment policy are keyed in the
            // UUID mint, and neither of these is one of the policies CloudFront publishes as a
            // managed catalogue entry, so each is an identifier the store simply holds nothing
            // under.
            Route::ResponseHeadersPolicyDelete => "3f0a1d52-6c4b-4f7a-9e21-8d5c0b7a1f34",
            Route::ContinuousDeploymentPolicyDelete => "b7c4e1a8-25d6-4f93-8a0e-16c9f3d8b2a5",
            // A trust store is addressed by the id its create minted: this kind's namespace
            // label over a token body.
            Route::TrustStoreDelete => "ts_1A2B3C4D5E6F7",
        }
    }

    /// The method and path of a route this suite drives through the generic caller, for the
    /// ones whose request is the path alone and carries no document.
    fn request(self) -> Option<(&'static str, String)> {
        let id = self.readable_unknown_id();
        let path = match self {
            Route::PublicKeyDelete => format!("/{API_VERSION}/public-key/{id}"),
            Route::ResponseHeadersPolicyDelete => {
                format!("/{API_VERSION}/response-headers-policy/{id}")
            }
            Route::ContinuousDeploymentPolicyDelete => {
                format!("/{API_VERSION}/continuous-deployment-policy/{id}")
            }
            Route::TrustStoreDelete => format!("/{API_VERSION}/trust-store/{id}"),
            Route::AnycastIpListUpdate
            | Route::ConnectionFunctionPublish
            | Route::DistributionTenantUpdate => return None,
        };
        Some(("DELETE", path))
    }

    /// Whether this route's model leaves `If-Match` optional, so a request carrying no header at
    /// all reaches the handler and is answered by it rather than at the request boundary.
    fn header_is_optional(self) -> bool {
        matches!(
            self,
            Route::PublicKeyDelete
                | Route::ResponseHeadersPolicyDelete
                | Route::ContinuousDeploymentPolicyDelete
        )
    }

    /// What this route answers an identifier it can read that the store holds nothing under,
    /// when the header DOES name a version: `(status, code)`.
    ///
    /// A route whose `If-Match` is a precondition on what it WRITES resolves the identifier and
    /// reports the resource absent, each under the code its own kind models for it. The
    /// connection function's PUBLISH does not: its header names the version of the stage it
    /// READS, and an id the store holds nothing under stands at no version for that header to
    /// name, so the header is the one that is "missing or not valid for the resource" (see
    /// `ops/publish_connection_function.rs`).
    fn under_a_readable_token(self) -> (u16, &'static str) {
        match self {
            Route::ConnectionFunctionPublish => (400, INVALID_IF_MATCH_CODE),
            Route::AnycastIpListUpdate | Route::DistributionTenantUpdate => (404, NOT_FOUND_CODE),
            // Each of these kinds models its own absent-resource error
            // (`smithy_query(query="operation",operation="DeletePublicKey,\
            // DeleteResponseHeadersPolicy,DeleteContinuousDeploymentPolicy,DeleteTrustStore")`),
            // all of them HTTP 404.
            Route::PublicKeyDelete => (404, "NoSuchPublicKey"),
            Route::ResponseHeadersPolicyDelete => (404, "NoSuchResponseHeadersPolicy"),
            Route::ContinuousDeploymentPolicyDelete => {
                (404, "NoSuchContinuousDeploymentPolicy")
            }
            Route::TrustStoreDelete => (404, NOT_FOUND_CODE),
        }
    }

    /// Drive this route under `if_match`, through the owning suite's own writer, or through the
    /// generic caller for a route whose request is the path alone.
    async fn call(self, router: &MultiServiceRouter, if_match: &str) -> Answer {
        let id = self.readable_unknown_id();
        match self {
            Route::AnycastIpListUpdate => {
                update_anycast_ip_list(router, id, Some(if_match), Some("ipv4"), None).await
            }
            Route::ConnectionFunctionPublish => {
                publish_connection_function(router, id, if_match).await
            }
            Route::DistributionTenantUpdate => {
                update_tenant(router, id, &update_xml(""), Some(if_match)).await
            }
            Route::PublicKeyDelete
            | Route::ResponseHeadersPolicyDelete
            | Route::ContinuousDeploymentPolicyDelete
            | Route::TrustStoreDelete => {
                let (method, path) = self.request().expect("the route carries no document");
                call(router, method, &path, None, Some(if_match)).await
            }
        }
    }

    /// Drive this route with NO `If-Match` header at all — only meaningful where the model
    /// leaves the member optional ([`Route::header_is_optional`]).
    async fn call_without_the_header(self, router: &MultiServiceRouter) -> Answer {
        let (method, path) = self
            .request()
            .expect("a route whose header is optional is one of the path-only deletes");
        call(router, method, &path, None, None).await
    }
}

/// Every route this suite covers, so each rule below is asserted on all of them.
fn routes() -> [Route; 7] {
    [
        Route::AnycastIpListUpdate,
        Route::ConnectionFunctionPublish,
        Route::DistributionTenantUpdate,
        Route::PublicKeyDelete,
        Route::ResponseHeadersPolicyDelete,
        Route::ContinuousDeploymentPolicyDelete,
        Route::TrustStoreDelete,
    ]
}

/// The shapes "the header carries no version token" takes on the wire. A header this service
/// strips before reading — a quoted entity tag, and the weak-comparison prefix — is stripped
/// here too, so what is left is still no version token.
fn headers_naming_no_version() -> Vec<(&'static str, String)> {
    vec![
        ("an empty header", String::new()),
        ("a bare word", "not-a-version".to_string()),
        (
            "the token alphabet in lower case",
            READABLE_TOKEN.to_lowercase(),
        ),
        ("a token too short", "E123".to_string()),
        (
            "a token one character too long",
            format!("{READABLE_TOKEN}0"),
        ),
        ("a quoted bare word", "\"not-a-version\"".to_string()),
        ("a weak bare word", "W/\"not-a-version\"".to_string()),
        ("the any-version form", "*".to_string()),
        (
            "a token carrying a separator",
            "E1A2B3-C4D5E6F7".to_string(),
        ),
    ]
}

/// RULE: a header that names no version at all is refused on the HEADER — 400
/// `InvalidIfMatchVersion` with the one sentence this service states for it — even though the
/// identifier the request addresses names no stored resource: the form of the value is decided
/// against the value itself, so no lookup precedes it.
#[tokio::test]
async fn a_header_naming_no_version_is_answered_by_the_routes_own_ordering() {
    let router = emulator();

    // Every route answers it the same way, because the form of the header is a fact of the
    // request alone: no store is consulted to decide it.
    let (expected_status, expected_code, expected_message) =
        (400, "InvalidIfMatchVersion", INVALID_IF_MATCH_SENTENCE);
    for route in routes() {
        for (header_case, header) in headers_naming_no_version() {
            let case = format!("{route:?} under {header_case}");
            let answer = route.call(&router, &header).await;
            assert_eq!(
                answer.status, expected_status,
                "case {case}: expected HTTP {expected_status}, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                expected_code,
                "case {case}: expected {expected_code}, got {:?} in {}",
                answer.error_code(),
                answer.raw
            );
            assert_eq!(
                answer.root().find_text("Message").unwrap_or_default(),
                expected_message,
                "case {case}: expected the sentence this refusal carries, got {}",
                answer.raw
            );
        }
    }
}

/// RULE, the other half: a header that CAN name a version leaves the answer to the route's own
/// contract for an identifier the store holds nothing under — the resource reported absent,
/// under the code that resource kind models for it.
#[tokio::test]
async fn a_header_naming_a_version_is_answered_by_the_routes_own_contract() {
    let router = emulator();

    for route in routes() {
        let (expected_status, expected_code) = route.under_a_readable_token();
        let case = format!("{route:?} under a readable version token");
        let answer = route.call(&router, READABLE_TOKEN).await;
        assert_eq!(
            answer.status, expected_status,
            "case {case}: expected HTTP {expected_status}, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            expected_code,
            "case {case}: expected {expected_code}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
    }
}

/// RULE, the MISSING half of it: "missing or not valid" states one condition of one header, so a
/// request that carries no `If-Match` at all — which is a request the handler sees only where the
/// model leaves the member optional — is refused exactly as a header naming no version is, and
/// just as early: ahead of the identifier, whose resource the store holds nothing for.
#[tokio::test]
async fn a_request_carrying_no_header_is_refused_for_the_missing_version() {
    let router = emulator();

    let optional: Vec<Route> = routes()
        .into_iter()
        .filter(|route| route.header_is_optional())
        .collect();
    assert!(
        !optional.is_empty(),
        "the model leaves If-Match optional on the delete routes this suite drives; the row \
         selection, not the service, is what broke"
    );

    for route in optional {
        let case = format!("{route:?} carrying no If-Match header");
        let answer = route.call_without_the_header(&router).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "InvalidIfMatchVersion",
            "case {case}: expected InvalidIfMatchVersion, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        assert_eq!(
            answer.root().find_text("Message").unwrap_or_default(),
            INVALID_IF_MATCH_SENTENCE,
            "case {case}: expected the sentence this refusal carries, got {}",
            answer.raw
        );
    }
}
