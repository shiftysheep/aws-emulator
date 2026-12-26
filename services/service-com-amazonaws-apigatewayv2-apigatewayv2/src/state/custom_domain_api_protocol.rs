// SPDX-License-Identifier: CC0-1.0

//! WHICH apis a custom domain name's ROUTING RULES may name, and which apis may be associated
//! with a record that evaluates them.
//!
//! API Gateway serves the routing rules of a custom domain name for REST APIs alone: a rule's
//! `invokeApi` action names the `{ApiId, Stage}` a matched request is invoked on, and the api
//! that stage belongs to has to be one of the REST APIs the older control plane owns
//! ([`super::cross_plane_apis::REST_PROTOCOL_TYPE`]) rather than one of the HTTP or WebSocket
//! apis this one does. The same restriction is what the service answers a request that would
//! MAP an api of another protocol onto a record whose `RoutingMode` evaluates rules: such a
//! record routes to REST APIs, so neither of its two kinds of statement may name another
//! protocol's api.
//!
//! The two sentences differ because the two requests ask for different things — a rule names
//! the api as its TARGET and is told which protocol type a target may have, while a mapping
//! ASSOCIATES an api with the record and is told which records an api of its protocol may be
//! associated with — so each is stated here once, beside the one reading both gates share.
//!
//! A module of its own under [`crate::state`], because this is one concern four writers share:
//! `CreateRoutingRule` and `PutRoutingRule` write the rules, `CreateApiMapping` and
//! `UpdateApiMapping` write the mappings, and none of them may disagree about which apis a
//! record admits or about the words the refusal carries.

use super::*;

/// The sentence a routing rule whose `invokeApi` action names an api of another protocol is
/// refused with: the whole of it is fixed text for this error class and interpolates nothing
/// from the request — not the identifier the action named, not the protocol the api speaks and
/// not the record the rule was written on.
pub const ROUTING_RULE_TARGET_PROTOCOL: &str =
    "Invalid API protocol type. Only the REST protocol type is supported.";

/// The sentence an api mapping that would associate an api of another protocol with a record
/// evaluating routing rules is refused with. Fixed text in the same way: it names the two
/// protocol types that may not be associated and the kind of `routingMode` that may not hold
/// them, and nothing from the request.
pub const ROUTING_RULES_DOMAIN_API_PROTOCOL: &str =
    "Currently, APIs with a protocol type of HTTP or WEBSOCKET cannot be associated to domains \
     that have a routingMode that uses RoutingRules.";

/// The `RoutingMode` values under which a record EVALUATES its routing rules, one entry per
/// spelling the two control planes give them: this service's own
/// (`smithy_query(query="shape", shape="RoutingMode")`: `API_MAPPING_ONLY | ROUTING_RULE_ONLY |
/// ROUTING_RULE_THEN_API_MAPPING`) and the REST plane's
/// (`BASE_PATH_MAPPING_ONLY | ROUTING_RULE_ONLY | ROUTING_RULE_THEN_BASE_PATH_MAPPING`), which
/// name the fall-through mode after that plane's own word for a mapping. The remaining value of
/// either enum reads the record's mappings alone, which is what a record stating no mode at all
/// carries ([`super::DEFAULT_ROUTING_MODE`]).
pub const ROUTING_RULE_MODES: &[&str] = &[
    "ROUTING_RULE_ONLY",
    "ROUTING_RULE_THEN_API_MAPPING",
    "ROUTING_RULE_THEN_BASE_PATH_MAPPING",
];

/// Whether a record carrying `routing_mode` evaluates its ROUTING RULES — the question both
/// gates below are asked of the record, and the one every reader of a mode states the same way
/// whichever plane spelled it.
///
/// A record stating no mode at all evaluates its mappings alone, and so does one stating a mode
/// neither plane's enum holds.
#[must_use]
pub fn uses_routing_rules(routing_mode: Option<&str>) -> bool {
    routing_mode.is_some_and(|mode| ROUTING_RULE_MODES.contains(&mode))
}

/// Whether `protocol_type` is the protocol of the apis a custom domain name evaluating routing
/// rules routes to: the REST protocol of the older control plane's APIs.
#[must_use]
pub fn is_rest_protocol(protocol_type: &str) -> bool {
    protocol_type == REST_PROTOCOL_TYPE
}

/// Whether any action of `actions` names an api the ACCOUNT HOLDS whose protocol is not the REST
/// one — the question the writers of a routing rule ask before they store it.
///
/// An identifier that resolves to no api of either control plane is NOT reported here: the
/// protocol gate is a statement about the api a rule would invoke, and an identifier naming no
/// api of the account resolves to no protocol at all, so what such a reference is answered with
/// is the writers' own reading of an unresolvable reference rather than this one.
///
/// Call it with NO store lock of this service held: resolving an identifier reads both planes'
/// stores ([`super::cross_plane_apis::resolved_api`]).
#[must_use]
pub fn names_an_api_of_another_protocol<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    actions: &[wire::RoutingRuleAction],
) -> bool {
    actions.iter().any(|action| {
        resolved_api(engine, &action.invoke_api.api_id)
            .is_some_and(|api| !is_rest_protocol(&api.protocol_type))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a record evaluates its routing rules under the modes that name them, whichever of
    /// the two control planes spelled the mode, and under no other value.
    #[test]
    fn only_a_routing_rule_mode_evaluates_rules() {
        // The rows span both planes' whole enums, a record stating no mode, and a value neither
        // enum holds.
        let cases: &[(&str, Option<&str>, bool)] = &[
            ("this plane's rules-only mode", Some("ROUTING_RULE_ONLY"), true),
            (
                "this plane's fall-through mode",
                Some("ROUTING_RULE_THEN_API_MAPPING"),
                true,
            ),
            (
                "the REST plane's fall-through mode",
                Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
                true,
            ),
            ("this plane's mappings-only mode", Some("API_MAPPING_ONLY"), false),
            (
                "the REST plane's mappings-only mode",
                Some("BASE_PATH_MAPPING_ONLY"),
                false,
            ),
            ("a record stating no mode", None, false),
            ("a value neither enum holds", Some("ROUTING_RULE"), false),
            ("the empty value", Some(""), false),
        ];
        for (case, mode, expected) in cases {
            let answered = uses_routing_rules(*mode);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected evaluating rules under {mode:?} to be {expected}, got \
                 {answered}"
            );
        }
    }

    /// RULE: the apis a record evaluating rules routes to are the REST ones, and the protocols
    /// this service's own control plane mints are not among them.
    #[test]
    fn only_the_rest_protocol_is_a_routing_rule_target() {
        // The rows span every value either plane reports for an api's protocol — this service's
        // whole `ProtocolType` enum (`smithy_query(query="shape", shape="ProtocolType")`:
        // `WEBSOCKET | HTTP`) and the REST plane's one protocol — and a value no plane reports.
        let mut cases: Vec<(&str, &str, bool)> =
            vec![("the REST plane's protocol", REST_PROTOCOL_TYPE, true)];
        for protocol in wire::PROTOCOL_TYPE_VALUES {
            cases.push(("a protocol of this plane's own apis", protocol, false));
        }
        cases.push(("another spelling of the REST protocol", "rest", false));
        cases.push(("no protocol at all", "", false));
        for (case, protocol_type, expected) in cases {
            let answered = is_rest_protocol(protocol_type);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {protocol_type:?} being a routing-rule target protocol \
                 to be {expected}, got {answered}"
            );
        }
    }

    /// RULE: a rule's action names an api of another protocol exactly when the identifier it
    /// carries resolves to an api of the account whose protocol is not the REST one — an
    /// identifier naming no api at all names no protocol.
    ///
    /// The rows here resolve against the OTHER plane's records; the apis this service's own
    /// store holds are driven over the wire, where a create mints them with the protocol it
    /// states (`tests/all/routing_rule_target_protocol.rs`).
    #[test]
    fn a_target_of_another_protocol_is_the_one_that_resolves_to_one() {
        use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as rest;

        let engine = ::engine::InMemoryEngine::new();
        {
            let owner = rest::service_state(&engine).expect("the REST control plane's store");
            let mut store = owner.lock();
            store.rest_apis.insert(
                "restapi0001".to_string(),
                rest::RestApiEntry {
                    id: "restapi0001".to_string(),
                    ..rest::RestApiEntry::default()
                },
            );
        }

        /// One `invokeApi` action naming `api_id`.
        fn action(api_id: &str) -> wire::RoutingRuleAction {
            wire::RoutingRuleAction {
                invoke_api: wire::RoutingRuleActionInvokeApi {
                    api_id: api_id.to_string(),
                    stage: "live".to_string(),
                    strip_base_path: None,
                },
            }
        }

        // (case, the identifiers the rule's actions name, is one of another protocol?)
        let cases: &[(&str, &[&str], bool)] = &[
            ("one REST target", &["restapi0001"], false),
            ("an identifier no plane holds", &["nosuchapi01"], false),
            (
                "a REST target beside an unresolvable one",
                &["restapi0001", "nosuchapi01"],
                false,
            ),
            ("two REST targets", &["restapi0001", "restapi0001"], false),
            ("no action at all", &[], false),
        ];
        for (case, api_ids, expected) in cases {
            let actions: Vec<wire::RoutingRuleAction> =
                api_ids.iter().map(|api_id| action(api_id)).collect();
            let answered = names_an_api_of_another_protocol(&engine, &actions);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected naming an api of another protocol to be {expected}, got \
                 {answered}"
            );
        }
    }
}
