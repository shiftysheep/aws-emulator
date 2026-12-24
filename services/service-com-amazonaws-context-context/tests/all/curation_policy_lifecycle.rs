// SPDX-License-Identifier: CC0-1.0

//! What `CreateCurationPolicy` persists, and what a read of the policy reports back.
//!
//! One rule, asserted over a table rather than over the one request a report cites: a
//! create stores the resource the request describes and answers with the projection
//! every later read of that resource computes from the store — the same identity, the
//! same policy document, the same window, the same revision token — so the create's
//! answer is a report on stored state rather than an echo of the request. A policy
//! starts as an unpublished DRAFT with no published version, which is why
//! `lastPublishedVersion` is absent and a read asking for a version number finds
//! nothing.
//!
//! The rows differ along what the rule generalises over: which optional members the
//! request carries (`description` present, empty and absent, `autoRejectAfterSeconds`
//! at each documented bound and absent, `tags` present), the `version` a read names
//! (absent, `DRAFT`, a number), and whether a `clientToken` is replayed with the same
//! parameters or with different ones.

use std::collections::HashMap;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateCurationPolicyInput,
    CreateCurationPolicyOutput, GetCurationPolicyInput, GetCurationPolicyOutput,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CURATION_POLICY_INPUT_SCHEMA,
    GET_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{mapping, seconds, Wire, ACCOUNT, REGION};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document" of 1 to 5,120 characters.
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// `CurationPolicyStatus`' value for a policy that has never been published.
const DRAFT: &str = "DRAFT";

/// The prefix a `CurationPolicyId` of this service carries, as the model's own
/// examples write one (`pol-6b8d0f2a4c1e4b7d9a3c5e7f1b3d5a8c`).
const ID_PREFIX: &str = "pol-";

/// A `CurationPolicyId` satisfying the member's pattern that names nothing.
const ABSENT_POLICY: &str = "pol-11111111111111111111111111111111";

/// The smallest `autoRejectAfterSeconds` its own doc admits: "Valid range: 86,400 (1
/// day) to 15,552,000 (180 days)."
const MIN_WINDOW: i64 = 86_400;

/// The largest one, from the same sentence.
const MAX_WINDOW: i64 = 15_552_000;

/// A `CreateCurationPolicy` request carrying only the two `@required` members.
fn create_input(name: &str) -> CreateCurationPolicyInput {
    CreateCurationPolicyInput {
        name: name.to_string(),
        policy_document: POLICY_DOCUMENT.to_string(),
        ..Default::default()
    }
}

/// The ARN a curation policy of this account carries —
/// `CurationPolicyArnString`'s pattern.
fn expected_curation_policy_arn(id: &str) -> String {
    format!("arn:aws:context:{REGION}:{ACCOUNT}:curation-policy/{id}")
}

/// `CreateCurationPolicy` over `input`, which must be served with the modelled 201.
async fn create(wire: &Wire, case: &str, input: &CreateCurationPolicyInput) -> CreateCurationPolicyOutput {
    wire.served(
        case,
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        input,
        201,
    )
    .await
}

/// `GetCurationPolicy` on `curation_policy_id` at `version`, which must be served.
async fn get(
    wire: &Wire,
    case: &str,
    curation_policy_id: &str,
    version: Option<&str>,
) -> GetCurationPolicyOutput {
    wire.served(
        case,
        "GetCurationPolicy",
        GET_CURATION_POLICY_INPUT_SCHEMA,
        &GetCurationPolicyInput {
            curation_policy_id: curation_policy_id.to_string(),
            version: version.map(str::to_string),
        },
        200,
    )
    .await
}

/// Every member of a policy as a read reports it, so a created resource and the one
/// read back are compared as one value.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    id: String,
    arn: String,
    name: String,
    status: String,
    policy_document: String,
    description: Option<String>,
    auto_reject_after_seconds: Option<i64>,
    last_published_version: Option<String>,
    revision_id: String,
}

/// That rendering of a create's answer.
fn created_report(created: &CreateCurationPolicyOutput) -> Reported {
    Reported {
        id: created.id.clone(),
        arn: created.arn.clone(),
        name: created.name.clone(),
        status: created.status.clone(),
        policy_document: created.policy_document.clone(),
        description: created.description.clone(),
        auto_reject_after_seconds: created.auto_reject_after_seconds,
        last_published_version: created.last_published_version.clone(),
        revision_id: created.revision_id.clone(),
    }
}

/// The same rendering of a read's answer.
fn read_report(read: &GetCurationPolicyOutput) -> Reported {
    Reported {
        id: read.id.clone(),
        arn: read.arn.clone(),
        name: read.name.clone(),
        status: read.status.clone(),
        policy_document: read.policy_document.clone(),
        description: read.description.clone(),
        auto_reject_after_seconds: read.auto_reject_after_seconds,
        last_published_version: read.last_published_version.clone(),
        revision_id: read.revision_id.clone(),
    }
}

/// A create persists the resource it describes, and the read of that resource reports
/// the same projection — whichever of the optional members the request carried.
#[tokio::test]
async fn a_created_curation_policy_is_read_back_as_it_was_stored() {
    let wire = Wire::new();
    let described = "Holds entity renames for review";
    let rows: Vec<(&str, CreateCurationPolicyInput, Option<&str>, Option<i64>)> = vec![
        (
            "only the required members",
            create_input("policy-minimal"),
            None,
            None,
        ),
        (
            "a description and the smallest documented auto-reject window",
            CreateCurationPolicyInput {
                description: Some(described.to_string()),
                auto_reject_after_seconds: Some(MIN_WINDOW),
                ..create_input("policy-reviewed")
            },
            Some(described),
            Some(MIN_WINDOW),
        ),
        (
            // `description`'s doc across this service: "An empty string is the same as
            // none."
            "an empty description, which is the same as none",
            CreateCurationPolicyInput {
                description: Some(String::new()),
                ..create_input("policy-undescribed")
            },
            None,
            None,
        ),
        (
            "tags and the largest documented auto-reject window",
            CreateCurationPolicyInput {
                tags: Some(HashMap::from([("team".to_string(), "data".to_string())])),
                auto_reject_after_seconds: Some(MAX_WINDOW),
                ..create_input("policy-tagged")
            },
            None,
            Some(MAX_WINDOW),
        ),
    ];

    for (case, input, description, window) in rows {
        let created = create(&wire, case, &input).await;

        assert!(
            created.id.starts_with(ID_PREFIX),
            "case {case:?}: expected an id under {ID_PREFIX:?}, got {:?}",
            created.id
        );
        assert!(
            !created.revision_id.is_empty(),
            "case {case:?}: expected a revision token on the working copy, got {:?}",
            created.revision_id
        );
        let expected = Reported {
            id: created.id.clone(),
            arn: expected_curation_policy_arn(&created.id),
            name: input.name.clone(),
            status: DRAFT.to_string(),
            policy_document: POLICY_DOCUMENT.to_string(),
            description: description.map(str::to_string),
            auto_reject_after_seconds: window,
            last_published_version: None,
            revision_id: created.revision_id.clone(),
        };
        let actual = created_report(&created);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the create to answer {expected:?}, got {actual:?}"
        );
        assert_eq!(
            seconds(created.created_at),
            seconds(created.updated_at),
            "case {case:?}: expected updatedAt to equal createdAt on a policy that has \
             never been updated, got {:?} and {:?}",
            seconds(created.created_at),
            seconds(created.updated_at)
        );

        let read = get(&wire, case, &created.id, None).await;
        let actual = read_report(&read);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the read to report the stored policy as \
             {expected:?}, got {actual:?}"
        );
        assert_eq!(
            (seconds(read.created_at), seconds(read.updated_at)),
            (seconds(created.created_at), seconds(created.updated_at)),
            "case {case:?}: expected the read to report the stored timestamps, got \
             ({:?}, {:?})",
            seconds(read.created_at),
            seconds(read.updated_at)
        );
    }
}

/// Two creates mint two policies: distinct ids, distinct ARNs and distinct revision
/// tokens, each readable on its own.
#[tokio::test]
async fn each_create_mints_its_own_policy() {
    let wire = Wire::new();
    let case = "two policies of the same name";
    let first = create(&wire, case, &create_input("policy-twice")).await;
    let second = create(&wire, case, &create_input("policy-twice")).await;

    assert_ne!(
        first.id, second.id,
        "case {case:?}: expected two ids, got {:?} twice",
        first.id
    );
    assert_ne!(
        first.revision_id, second.revision_id,
        "case {case:?}: expected two revision tokens, got {:?} twice",
        first.revision_id
    );
    for (label, created) in [("the first", &first), ("the second", &second)] {
        let read = get(&wire, label, &created.id, None).await;
        assert_eq!(
            read.id, created.id,
            "case {label:?}: expected the read of {:?} to report it, got {:?}",
            created.id, read.id
        );
    }
}

/// `autoRejectAfterSeconds` is bounded by the range its own doc publishes, which is
/// narrower than the `@range` its shape models — so a value the boundary walk admits
/// is still refused, on each bound and one past it either way.
#[tokio::test]
async fn the_auto_reject_window_is_bounded_by_its_documented_range() {
    let wire = Wire::new();
    // `None` is "accepted"; `Some(text)` is "refused with `text` in the message".
    let rows: &[(&str, i64, Option<String>)] = &[
        (
            "one second, which the shape's own range admits",
            1,
            Some(format!(
                "autoRejectAfterSeconds must be from {MIN_WINDOW} to {MAX_WINDOW}."
            )),
        ),
        (
            "one second below the documented minimum",
            MIN_WINDOW - 1,
            Some(format!(
                "autoRejectAfterSeconds must be from {MIN_WINDOW} to {MAX_WINDOW}."
            )),
        ),
        ("the documented minimum", MIN_WINDOW, None),
        ("a week, inside the range", 604_800, None),
        ("the documented maximum", MAX_WINDOW, None),
        (
            "one second past the documented maximum",
            MAX_WINDOW + 1,
            Some(
                "Value at 'autoRejectAfterSeconds' failed to satisfy constraint".to_string(),
            ),
        ),
    ];

    for (case, window, refusal) in rows {
        let input = CreateCurationPolicyInput {
            auto_reject_after_seconds: Some(*window),
            ..create_input("policy-window")
        };
        match refusal {
            None => {
                let created = create(&wire, case, &input).await;
                assert_eq!(
                    created.auto_reject_after_seconds,
                    Some(*window),
                    "case {case:?}: expected the window to be stored, got {:?}",
                    created.auto_reject_after_seconds
                );
            }
            Some(expected) => {
                let (status, code, message) = wire
                    .refused(
                        case,
                        "CreateCurationPolicy",
                        CREATE_CURATION_POLICY_INPUT_SCHEMA,
                        &input,
                    )
                    .await;
                assert_eq!(
                    (status, code.as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: expected the modelled 400, got ({status}, {code:?}, \
                     {message:?})"
                );
                assert!(
                    message.contains(expected.as_str()),
                    "case {case:?}: expected {expected:?} in the message, got {message:?}"
                );
            }
        }
    }
}

/// A `clientToken` retried with the same parameters returns the policy the first
/// request created; the same token carrying different parameters is refused by name.
#[tokio::test]
async fn a_client_token_replays_the_policy_it_first_created() {
    let wire = Wire::new();
    let token = "curation-policy-create-token";
    let input = CreateCurationPolicyInput {
        client_token: Some(token.to_string()),
        ..create_input("policy-idempotent")
    };

    let case = "the same token and the same parameters";
    let first = create(&wire, case, &input).await;
    let again = create(&wire, case, &input).await;
    assert_eq!(
        created_report(&again),
        created_report(&first),
        "case {case:?}: expected the retry to answer with the policy the first request \
         created, got {:?}",
        created_report(&again)
    );

    let case = "the same token with a different policy document";
    let (status, code, message) = wire
        .refused(
            case,
            "CreateCurationPolicy",
            CREATE_CURATION_POLICY_INPUT_SCHEMA,
            &CreateCurationPolicyInput {
                policy_document: "forbid(principal, action, resource);".to_string(),
                ..input.clone()
            },
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled 400, got ({status}, {code:?}, {message:?})"
    );
    assert!(
        message.contains("clientToken"),
        "case {case:?}: expected the message to name clientToken, got {message:?}"
    );

    let case = "another token";
    let other = create(
        &wire,
        case,
        &CreateCurationPolicyInput {
            client_token: Some("curation-policy-create-token-2".to_string()),
            ..create_input("policy-idempotent")
        },
    )
    .await;
    assert_ne!(
        other.id, first.id,
        "case {case:?}: expected a second policy, got {:?} twice",
        first.id
    );
}

/// A read resolves the `version` it names: an absent member and `DRAFT` both report
/// the working copy, while a version number a policy has never published — and a
/// policy this account does not hold at all — is the modelled 404.
#[tokio::test]
async fn a_read_resolves_the_version_it_names() {
    let wire = Wire::new();
    let created = create(&wire, "a policy to read", &create_input("policy-versions")).await;

    for version in [None, Some(DRAFT)] {
        let case = format!("version {version:?}");
        let read = get(&wire, &case, &created.id, version).await;
        assert_eq!(
            read_report(&read),
            created_report(&created),
            "case {case:?}: expected the working copy, got {:?}",
            read_report(&read)
        );
    }

    // `CurationPolicyVersionString` is a decimal published version ("1", "2", and so
    // on) of 1 to 6 digits; a DRAFT has published none of them.
    for version in ["1", "2", "999999"] {
        let case = format!("published version {version:?} of a policy with none");
        let (status, code, message) = wire
            .refused(
                &case,
                "GetCurationPolicy",
                GET_CURATION_POLICY_INPUT_SCHEMA,
                &GetCurationPolicyInput {
                    curation_policy_id: created.id.clone(),
                    version: Some(version.to_string()),
                },
            )
            .await;
        let expected = format!("Curation policy {} has no version {version}.", created.id);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the modelled 404 stating {expected:?}, got ({status}, \
             {code:?}, {message:?})"
        );
    }

    let case = "a policy this account does not hold";
    let (status, code, message) = wire
        .refused(
            case,
            "GetCurationPolicy",
            GET_CURATION_POLICY_INPUT_SCHEMA,
            &GetCurationPolicyInput {
                curation_policy_id: ABSENT_POLICY.to_string(),
                version: None,
            },
        )
        .await;
    let expected = format!("Curation policy not found: {ABSENT_POLICY}");
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (404, "ResourceNotFoundException", expected.as_str()),
        "case {case:?}: expected the modelled 404 stating {expected:?}, got ({status}, \
         {code:?}, {message:?})"
    );
}

/// A created policy is one the rest of the service can reference: `curationPolicyIds`
/// requires each entry to exist ("If a policy doesn't exist, the request fails with
/// ResourceNotFoundException"), so a policy this store now holds is accepted by
/// either identifier form the member takes, while one it does not hold is still
/// refused.
#[tokio::test]
async fn a_created_policy_is_one_an_agent_context_can_reference() {
    let wire = Wire::new();
    let held = wire.create_connection("a held connection", "my-source").await;
    let policy = create(
        &wire,
        "a policy to reference",
        &create_input("policy-referenced"),
    )
    .await;

    for (case, identifier) in [
        ("by its id", policy.id.clone()),
        ("by its ARN", expected_curation_policy_arn(&policy.id)),
    ] {
        let created: CreateAgentContextOutput = wire
            .served(
                case,
                "CreateAgentContext",
                CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
                &CreateAgentContextInput {
                    connection_mappings: vec![mapping(&held.id)],
                    curation_policy_ids: Some(vec![identifier.clone()]),
                    ..Default::default()
                },
                201,
            )
            .await;
        assert!(
            !created.id.is_empty(),
            "case {case:?}: expected an agent context referencing {identifier:?}, got {created:?}"
        );
    }

    let case = "an id this account does not hold";
    let (status, code, message) = wire
        .refused(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&held.id)],
                curation_policy_ids: Some(vec![ABSENT_POLICY.to_string()]),
                ..Default::default()
            },
        )
        .await;
    let expected = format!("Curation policy not found: {ABSENT_POLICY}");
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (404, "ResourceNotFoundException", expected.as_str()),
        "case {case:?}: expected the modelled 404 stating {expected:?}, got ({status}, \
         {code:?}, {message:?})"
    );
}
