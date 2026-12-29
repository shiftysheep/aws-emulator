// SPDX-License-Identifier: CC0-1.0

//! Which `TypeName`s this API acts on: every resource type this emulator's CloudFormation
//! registry holds an Amazon-Web-Services-published record for.
//!
//! The rule every case here holds the service to: **a resource type the public registry holds
//! a record for is one every operation of this API acts on — whether or not a template of this
//! emulator may DECLARE one, because a registry read creates nothing and a published type this
//! emulator provisions no resource of is still in every account's and Region's registry — so an
//! operation naming such a type is answered, or refused on the REQUEST's own merits (the action
//! gate for an event the provider declares no handler for, the resource's own existence for a
//! read), and never reported as a type that cannot be found.**
//!
//! The two answers state different facts. `TypeNotFoundException` says the type name itself
//! names nothing, which sends a caller looking for a typo in a name it spelled correctly and
//! tells a client that classifies the refusal as permanent to give up on a type the registry
//! publishes; a refusal about the request says the call can succeed once the caller changes
//! what it carried, and an empty listing says the account holds none of the type.
//!
//! The first case is the whole catalogue: the registry's own membership question
//! (`service_com_amazonaws_cloudformation_cloudformation::state::registry`) against this
//! service's, so the API that REPORTS a type and the API that acts on one cannot disagree about
//! which types exist — and no list of names is written here for it. The wire cases then span the
//! class the two catalogues used to differ over: published types a template of this emulator may
//! not declare, taken from several owning services, each listed, read and spelled wrong, beside a
//! published type whose provider declares no `list` handler (refused on the action) and a
//! published one whose namespace a refused row also uses — so what is asserted is a rule about
//! the registry record rather than about one namespace. Those rows are READ from the catalogue
//! that owns that class rather than copied out of it ([`published_without_a_provisioner`]), so a
//! type this workspace gains a provisioner for moves a row rather than stranding one.
//!
//! The sibling suites state the neighbouring halves: `registered_resource_types` what a type the
//! registry publishes NO record for is refused with, `catalogued_type_registry_records` the same
//! rule for the types whose handler block the workspace records, and `unsupported_actions` the
//! action gate itself.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use service_com_amazonaws_cloudcontrol_cloudapiservice::state::type_is_registered;
use service_com_amazonaws_cloudformation_cloudformation::state::published_resource_types::PUBLISHED_RESOURCE_TYPES;
use service_com_amazonaws_cloudformation_cloudformation::state::registry::{
    aws_published_resource_types, holds_aws_published_resource_type,
};
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::is_published;
use service_common::cfn_provisioning::{declares_handler, handler};

use super::emulator::{code, descriptions, message, progress, text, Emulator};
use super::unsupported_actions::assert_unsupported;

/// The modelled refusal of a type the registry holds no record for.
const TYPE_NOT_FOUND: &str = "TypeNotFoundException";

/// The status this service answers a refusal with — the recorded wire status, which is not the
/// `@httpError 404` the model annotates `TypeNotFoundException` with.
const REFUSAL_STATUS: u16 = 400;

/// How many rows the wire cases below drive: enough to span several owning services, few enough
/// to keep the suite to the handful of calls the rule needs.
const ROWS: usize = 5;

/// How many times [`near_miss`] may lengthen a name before giving up, so a catalogue that grew to
/// publish one of its candidates fails the case rather than spinning.
const MAX_LENGTHENINGS: usize = 8;

/// Published resource types a template of this emulator may NOT declare, one per owning service:
/// the class the registry holds a record for and nothing here provisions a resource of.
///
/// Catalog source: the entries of
/// `service_com_amazonaws_cloudformation_cloudformation::state::published_resource_types`, READ
/// here rather than copied out of it. WHICH names that catalogue carries is its own to decide and
/// changes: it and the template catalogue state one thing each and are disjoint, so a type this
/// workspace GAINS a provisioner for leaves it for the other one and is covered by the sibling
/// suite for declarable types instead. A row spelled out here by hand would go on stating that
/// catalogue's membership after it had stopped holding it — a fact about this file rather than
/// about the registry.
///
/// The rows are taken from ACROSS that catalogue, one per owning service, so what the wire cases
/// assert is a rule about the registry record rather than about one namespace; and from the types
/// whose provider declares the handlers those cases run, because a type whose provider declares no
/// `list` or `read` handler is refused on the ACTION instead — the discriminating control below,
/// and [`super::unsupported_actions`]' own subject.
fn published_without_a_provisioner() -> Vec<&'static str> {
    let mut one_per_namespace: BTreeMap<&'static str, &'static str> = BTreeMap::new();
    for type_name in PUBLISHED_RESOURCE_TYPES.iter().copied() {
        if is_published(type_name)
            || !declares_handler(type_name, handler::LIST)
            || !declares_handler(type_name, handler::READ)
        {
            continue;
        }
        one_per_namespace
            .entry(namespace_of(type_name))
            .or_insert(type_name);
    }
    let candidates: Vec<&'static str> = one_per_namespace.into_values().collect();
    let stride = (candidates.len() / ROWS).max(1);
    candidates.into_iter().step_by(stride).take(ROWS).collect()
}

/// The namespace `type_name` is published under: the publisher and service segments of the
/// three-segment name, which together name the service that owns the type.
fn namespace_of(type_name: &'static str) -> &'static str {
    match type_name.rfind("::") {
        Some(end) => &type_name[..end],
        None => type_name,
    }
}

/// A name of the right SHAPE the registry holds no record for: `type_name` with one more
/// character, which publishes nothing — lengthened again while a catalogue does publish the
/// candidate, so the row states "no registry record stands behind this name" however the
/// catalogues grow.
fn near_miss(type_name: &str) -> String {
    let mut candidate = format!("{type_name}s");
    for _ in 0..MAX_LENGTHENINGS {
        if !type_is_registered(&candidate) {
            return candidate;
        }
        candidate.push('s');
    }
    panic!("case {type_name:?}: every lengthening of this name up to {candidate:?} is published")
}

/// A published type whose provider declares NO `list` handler, so a listing of it is refused on
/// the ACTION rather than on the type — the discriminating control for the rows above.
const UNLISTABLE_PUBLISHED_TYPE: &str = "AWS::AppStream::AppBlock";

#[test]
fn every_type_the_registry_holds_a_record_for_is_one_this_api_acts_on() {
    let mut catalogued = 0_usize;
    let mut without_a_provisioner = 0_usize;
    for type_name in aws_published_resource_types() {
        catalogued += 1;
        assert!(
            type_is_registered(type_name),
            "case {type_name:?}: the CloudFormation registry holds a record for this type, so \
             this API must act on it, got type_is_registered = false"
        );
        if !is_published(type_name) {
            without_a_provisioner += 1;
        }
    }
    assert!(
        catalogued > 1,
        "expected the registry to hold records for more than one resource type, got {catalogued}"
    );
    // The class this suite is about exists: published types the TEMPLATE catalogue does not
    // carry. Without it the case above would be vacuous.
    assert!(
        without_a_provisioner > 1,
        "expected the registry to hold records for published types a template may not declare, \
         got {without_a_provisioner}"
    );

    // And the rows the wire cases use are of that class, each from an owning service of its own
    // rather than types that happen to be declarable or to share one namespace.
    let rows = published_without_a_provisioner();
    assert_eq!(
        rows.len(),
        ROWS,
        "expected {ROWS} published types a template may not declare to drive the wire cases, got \
         {rows:?}"
    );
    let namespaces: BTreeSet<&str> = rows.iter().copied().map(namespace_of).collect();
    assert_eq!(
        namespaces.len(),
        rows.len(),
        "expected every row to come from an owning service of its own, got {rows:?}"
    );
    for type_name in &rows {
        assert!(
            holds_aws_published_resource_type(type_name) && !is_published(type_name),
            "case {type_name:?}: the wire cases are about published types a template may not \
             declare, got holds_aws_published_resource_type = {}, is_published = {}",
            holds_aws_published_resource_type(type_name),
            is_published(type_name)
        );
        let missed = near_miss(type_name);
        assert!(
            !type_is_registered(&missed),
            "case {missed:?}: nothing publishes this name, so no registry record stands behind it, \
             got type_is_registered = true"
        );
    }
}

#[tokio::test]
async fn a_published_type_with_no_provisioner_here_is_listed_and_read() {
    let emulator = Emulator::new();

    for type_name in published_without_a_provisioner() {
        // The listing: served, echoing the type it is a listing of, reporting the empty
        // inventory of an account that holds none of the type — not a refusal about the name.
        let (status, listed) = emulator
            .cc(
                "ListResources",
                Emulator::list_request(type_name, None, None, None),
            )
            .await;
        assert_eq!(
            (status, code(&listed)),
            (200, String::new()),
            "case {type_name:?}: the registry holds a record for the type, so the listing must be \
             served, got {status} with body {listed:?}"
        );
        assert_eq!(
            text(&listed, "TypeName"),
            type_name.to_string(),
            "case {type_name:?}: the listing must echo the type it is of, got {listed:?}"
        );
        assert!(
            descriptions(&listed).is_empty(),
            "case {type_name:?}: nothing was created, so the page must be empty, got {listed:?}"
        );
        assert!(
            listed["NextToken"].is_null(),
            "case {type_name:?}: an inventory that ran out names no position to resume at, got \
             {listed:?}"
        );

        // The read of a resource nothing created: refused on the RESOURCE, never on the type.
        let (status, read) = emulator.get(type_name, "nothing-created-this").await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {type_name:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {read:?}"
        );
        assert!(
            !code(&read).contains(TYPE_NOT_FOUND)
                && message(&read) != format!("The type '{type_name}' cannot be found."),
            "case {type_name:?}: the registry holds a record for the type, so a read of a resource \
             nothing created must be refused on the resource, got {read:?}"
        );
        assert!(
            code(&read).contains("ResourceNotFoundException"),
            "case {type_name:?}: expected ResourceNotFoundException, got {:?}",
            code(&read)
        );
    }
}

#[tokio::test]
async fn a_name_the_registry_holds_no_record_for_is_still_refused() {
    let emulator = Emulator::new();

    for type_name in published_without_a_provisioner()
        .into_iter()
        .map(near_miss)
    {
        let type_name = type_name.as_str();
        for (operation, (status, body)) in [
            (
                "ListResources",
                emulator
                    .cc(
                        "ListResources",
                        Emulator::list_request(type_name, None, None, None),
                    )
                    .await,
            ),
            (
                "GetResource",
                emulator.get(type_name, "nothing-created-this").await,
            ),
            (
                "CreateResource",
                emulator.create(type_name, &json!({ "Name": "x" }), None).await,
            ),
        ] {
            let case = format!("{type_name} ({operation})");
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body:?}"
            );
            assert!(
                code(&body).contains(TYPE_NOT_FOUND),
                "case {case:?}: expected {TYPE_NOT_FOUND}, got {:?}",
                code(&body)
            );
            assert_eq!(
                message(&body),
                format!("The type '{type_name}' cannot be found."),
                "case {case:?}: unexpected wording"
            );
            assert!(
                progress(&body).is_null(),
                "case {case:?}: a refused request mints no resource operation, got {body:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_published_type_whose_provider_declares_no_list_handler_is_refused_on_the_action() {
    let emulator = Emulator::new();
    let type_name = UNLISTABLE_PUBLISHED_TYPE;
    assert!(
        type_is_registered(type_name),
        "case {type_name:?}: the registry holds a record for this type, so the listing must reach \
         the action gate"
    );

    let (status, body) = emulator
        .cc(
            "ListResources",
            Emulator::list_request(type_name, None, None, None),
        )
        .await;
    assert_unsupported(status, &body, type_name, "LIST", type_name);

    // And the sibling of the same namespace, whose provider DOES declare one, is listed: the
    // refusal above is about the type's handler block rather than about its namespace.
    let listable = "AWS::AppStream::AppBlockBuilder";
    let (status, listed) = emulator
        .cc(
            "ListResources",
            Emulator::list_request(listable, None, None, None),
        )
        .await;
    assert_eq!(
        (status, code(&listed)),
        (200, String::new()),
        "case {listable:?}: a published type whose provider declares a list handler must be \
         listed, got {status} with body {listed:?}"
    );
    assert_eq!(
        text(&listed, "TypeName"),
        listable.to_string(),
        "case {listable:?}: the listing must echo the type it is of, got {listed:?}"
    );
    assert!(
        descriptions(&listed).is_empty(),
        "case {listable:?}: nothing was created, so the page must be empty, got {listed:?}"
    );

    // The READ of the unlistable type is reached too: its provider declares a `read` handler, so
    // a resource nothing created is refused on the resource rather than on the type or the action.
    let absent = format!(
        "arn:aws:appstream:{}:{}:app-block/nothing-created-this",
        super::emulator::SIGNING_REGION,
        engine::emulator_account_id()
    );
    let (status, read) = emulator.get(type_name, &absent).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {type_name:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {read:?}"
    );
    assert!(
        code(&read).contains("ResourceNotFoundException"),
        "case {type_name:?}: expected ResourceNotFoundException, got {:?} with body {read:?}",
        code(&read)
    );
    // The wording is the handler invocation's own: the type, the identifier as the owning handler
    // renders it, the handler error code, and the token the invocation was carried out under —
    // which is the one part of it this emulator mints per call, so it is asserted as a token
    // rather than as a value.
    let reported = message(&read);
    let prefix = format!(
        "{type_name} Handler returned status FAILED: Resource of type '{type_name}' with \
         identifier '{absent}' was not found. (HandlerErrorCode: NotFound, RequestToken: "
    );
    assert!(
        reported.starts_with(&prefix) && reported.ends_with(')'),
        "case {type_name:?}: expected {prefix:?}<RequestToken>), got {reported:?}"
    );
    let token = &reported[prefix.len()..reported.len() - 1];
    assert!(
        !token.is_empty() && token.chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
        "case {type_name:?}: expected the refusal to name the token the invocation ran under, got \
         {token:?}"
    );
}
