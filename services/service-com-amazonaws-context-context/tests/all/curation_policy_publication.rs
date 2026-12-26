// SPDX-License-Identifier: CC0-1.0

//! What publishing a curation policy does to the resource, and what every later read
//! of it reports.
//!
//! One rule, asserted over a table rather than over the one request a report cites:
//! `CreateCurationPolicyVersion` freezes the working copy as the next numbered version
//! — 1 on a policy that has published none and the one after the newest on every later
//! call — and the resource it answers with becomes ACTIVE, reports that number as
//! `lastPublishedVersion` and carries a fresh `revisionId`, while each version already
//! published keeps the members it was frozen with. A publication is admitted only by
//! the working copy's current revision token and only while the policy still exists.
//!
//! The rows differ along what the rule generalises over: which optional members the
//! working copy carries (`description` present and absent, `autoRejectAfterSeconds` at
//! each documented bound and absent), how many times the policy is published, which
//! version a read names, which revision token a publication presents, and whether a
//! `clientToken` is replayed with the same parameters or with different ones.

use std::time::SystemTime;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateCurationPolicyInput, CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, GetCurationPolicyInput, GetCurationPolicyOutput,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    GET_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{seconds, Wire, ACCOUNT, REGION};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document" of 1 to 5,120 characters.
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// `CurationPolicyStatus`: "The policy has never been published, so no agent context
/// enforces it."
const DRAFT: &str = "DRAFT";

/// `CurationPolicyStatus`: "The policy has a published version, which the agent
/// contexts associated with it enforce."
const ACTIVE: &str = "ACTIVE";

/// A `CurationPolicyId` satisfying the member's pattern that names nothing.
const ABSENT_POLICY: &str = "pol-11111111111111111111111111111111";

/// The smallest `autoRejectAfterSeconds` its own doc admits: "Valid range: 86,400 (1
/// day) to 15,552,000 (180 days)."
const MIN_WINDOW: i64 = 86_400;

/// The largest one, from the same sentence.
const MAX_WINDOW: i64 = 15_552_000;

/// The last version number `CurationPolicyVersionString` can spell (`@length(1..6)`,
/// `^[1-9][0-9]{0,5}$`), which is the last one a policy can report.
const MAX_VERSION: u32 = 999_999;

/// A `CreateCurationPolicy` request carrying only the two `@required` members.
fn create_input(name: &str) -> CreateCurationPolicyInput {
    CreateCurationPolicyInput {
        name: name.to_string(),
        policy_document: POLICY_DOCUMENT.to_string(),
        ..Default::default()
    }
}

/// A `CreateCurationPolicyVersion` request.
fn publish_input(
    curation_policy_id: &str,
    revision_id: &str,
    client_token: Option<&str>,
) -> CreateCurationPolicyVersionInput {
    CreateCurationPolicyVersionInput {
        curation_policy_id: curation_policy_id.to_string(),
        revision_id: revision_id.to_string(),
        client_token: client_token.map(str::to_string),
    }
}

/// The ARN a curation policy of this account carries —
/// `CurationPolicyArnString`'s pattern.
fn expected_curation_policy_arn(id: &str) -> String {
    format!("arn:aws:context:{REGION}:{ACCOUNT}:curation-policy/{id}")
}

/// `CreateCurationPolicy` over `input`, which must be served.
async fn create(
    wire: &Wire,
    case: &str,
    input: &CreateCurationPolicyInput,
) -> CreateCurationPolicyOutput {
    wire.served(
        case,
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        input,
        200,
    )
    .await
}

/// `CreateCurationPolicyVersion` over `input`, which must be served.
async fn publish(
    wire: &Wire,
    case: &str,
    input: &CreateCurationPolicyVersionInput,
) -> CreateCurationPolicyVersionOutput {
    wire.served(
        case,
        "CreateCurationPolicyVersion",
        CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
        input,
        200,
    )
    .await
}

/// The status, code and message `CreateCurationPolicyVersion` refuses `input` with.
async fn publish_refusal(
    wire: &Wire,
    case: &str,
    input: &CreateCurationPolicyVersionInput,
) -> (u16, String, String) {
    wire.refused(
        case,
        "CreateCurationPolicyVersion",
        CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
        input,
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

/// Every member of a curation policy as a read reports it, so what a publication
/// answered and what a read of the same version reports are compared as one value.
#[derive(Debug, Clone, PartialEq, Eq)]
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

/// The same rendering of a publication's answer.
fn published_report(published: &CreateCurationPolicyVersionOutput) -> Reported {
    Reported {
        id: published.id.clone(),
        arn: published.arn.clone(),
        name: published.name.clone(),
        status: published.status.clone(),
        policy_document: published.policy_document.clone(),
        description: published.description.clone(),
        auto_reject_after_seconds: published.auto_reject_after_seconds,
        last_published_version: published.last_published_version.clone(),
        revision_id: published.revision_id.clone(),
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

/// A publication freezes the working copy as the next version, leaves the resource
/// ACTIVE under a fresh revision token, and every version it has frozen stays readable
/// exactly as it was published.
#[tokio::test]
async fn publishing_a_working_copy_freezes_it_as_the_next_version() {
    let wire = Wire::new();
    let described = "Holds entity renames for review";
    // The rows differ in the optional members the working copy carries and in how many
    // times it is published; `CurationPolicyVersionString` is "a decimal string ("1",
    // "2", and so on). Each CreateCurationPolicyVersion call creates the next version".
    let rows: Vec<(&str, CreateCurationPolicyInput, u32)> = vec![
        (
            "a working copy with only the required members, published once",
            create_input("policy-published-once"),
            1,
        ),
        (
            "a described working copy at the smallest documented window, published twice",
            CreateCurationPolicyInput {
                description: Some(described.to_string()),
                auto_reject_after_seconds: Some(MIN_WINDOW),
                ..create_input("policy-published-twice")
            },
            2,
        ),
        (
            "a working copy at the largest documented window, published three times",
            CreateCurationPolicyInput {
                auto_reject_after_seconds: Some(MAX_WINDOW),
                ..create_input("policy-published-thrice")
            },
            3,
        ),
    ];

    for (case, input, publications) in rows {
        let created = create(&wire, case, &input).await;
        assert_eq!(
            (created.status.as_str(), created.last_published_version.clone()),
            (DRAFT, None),
            "case {case:?}: expected a policy that has published nothing to start as \
             {DRAFT} with no version, got ({:?}, {:?})",
            created.status,
            created.last_published_version
        );

        let mut revision = created.revision_id.clone();
        // What each version was frozen with, by the number it was published under.
        let mut frozen: Vec<(String, Reported)> = Vec::new();

        for publication in 1..=publications {
            let case = format!("{case} (publication {publication})");
            let version = publication.to_string();
            let published =
                publish(&wire, &case, &publish_input(&created.id, &revision, None)).await;

            let expected = Reported {
                status: ACTIVE.to_string(),
                last_published_version: Some(version.clone()),
                revision_id: published.revision_id.clone(),
                arn: expected_curation_policy_arn(&created.id),
                ..created_report(&created)
            };
            let actual = published_report(&published);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the publication to answer {expected:?}, got \
                 {actual:?}"
            );
            assert_ne!(
                published.revision_id, revision,
                "case {case:?}: expected the publication to advance the working copy's \
                 revision token, got {:?} twice",
                published.revision_id
            );
            assert!(
                seconds(published.updated_at) >= seconds(published.created_at),
                "case {case:?}: expected updatedAt to be at or after createdAt, got {:?} \
                 and {:?}",
                seconds(published.updated_at),
                seconds(published.created_at)
            );

            // The working copy a later read serves is the one the publication left.
            for named in [None, Some("DRAFT")] {
                let read = get(&wire, &case, &created.id, named).await;
                let actual = read_report(&read);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected a read naming {named:?} to report the \
                     published working copy as {expected:?}, got {actual:?}"
                );
            }

            revision = published.revision_id.clone();
            frozen.push((version, published_report(&published)));

            // Every version frozen so far still reports the members it was published
            // with — its own revision token included — while the resource's newest
            // published version moves on.
            for (version, snapshot) in &frozen {
                let read = get(&wire, &case, &created.id, Some(version)).await;
                let expected = Reported {
                    last_published_version: published.last_published_version.clone(),
                    ..snapshot.clone()
                };
                let actual = read_report(&read);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected version {version} to stay frozen as \
                     {expected:?}, got {actual:?}"
                );
            }
        }

        // The version after the newest one has never been published.
        let case = format!("{case} (the version after the newest)");
        let unpublished = (publications + 1).to_string();
        let (status, code, message) = wire
            .refused(
                &case,
                "GetCurationPolicy",
                GET_CURATION_POLICY_INPUT_SCHEMA,
                &GetCurationPolicyInput {
                    curation_policy_id: created.id.clone(),
                    version: Some(unpublished.clone()),
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled 404 for version {unpublished}, got \
             ({status}, {code:?}, {message:?})"
        );
    }
}

/// A publication is admitted only by the working copy's current revision token, and
/// only for a policy this account holds; a refused one leaves the resource untouched.
#[tokio::test]
async fn a_publication_is_admitted_only_by_the_current_revision() {
    let wire = Wire::new();
    let created = create(&wire, "a policy to publish", &create_input("policy-revisions")).await;
    let published = publish(
        &wire,
        "the first publication",
        &publish_input(&created.id, &created.revision_id, None),
    )
    .await;

    // `CurationPolicyRevision` is "an opaque revision token … AWS Context generates it
    // and compares it exactly", so every token that is not the current one is refused
    // the same way — whether this service never minted it or the working copy has moved
    // past it.
    let rows: Vec<(&str, String)> = vec![
        (
            "a token no revision of this policy ever carried",
            "not-the-current-revision".to_string(),
        ),
        (
            "the revision the create reported, which the publication advanced past",
            created.revision_id.clone(),
        ),
    ];

    for (case, revision) in rows {
        let (status, code, message) =
            publish_refusal(&wire, case, &publish_input(&created.id, &revision, None)).await;
        let expected = format!(
            "The revisionId {revision} doesn't match the current revision of curation \
             policy {}. Read the curation policy to get its current revisionId, and then \
             retry the request.",
            created.id
        );
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (409, "ConflictException", expected.as_str()),
            "case {case:?}: expected the modelled 409 stating {expected:?}, got ({status}, \
             {code:?}, {message:?})"
        );

        let read = get(&wire, case, &created.id, None).await;
        assert_eq!(
            read_report(&read),
            published_report(&published),
            "case {case:?}: expected the refused publication to leave the policy as the \
             first publication left it, got {:?}",
            read_report(&read)
        );
    }

    let case = "a policy this account does not hold";
    let (status, code, message) = publish_refusal(
        &wire,
        case,
        &publish_input(ABSENT_POLICY, &published.revision_id, None),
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

/// A `clientToken` retried with the same parameters returns the policy the first
/// publication produced instead of publishing another version; the same token carrying
/// different parameters is refused by name.
#[tokio::test]
async fn a_client_token_replays_the_publication_it_first_made() {
    let wire = Wire::new();
    let created = create(&wire, "a policy to publish", &create_input("policy-replayed")).await;
    let other = create(&wire, "another policy", &create_input("policy-replayed-other")).await;
    let token = "curation-policy-publish-token";

    let case = "the same token and the same parameters";
    let first = publish(
        &wire,
        case,
        &publish_input(&created.id, &created.revision_id, Some(token)),
    )
    .await;
    let again = publish(
        &wire,
        case,
        &publish_input(&created.id, &created.revision_id, Some(token)),
    )
    .await;
    assert_eq!(
        published_report(&again),
        published_report(&first),
        "case {case:?}: expected the retry to answer with the policy the first \
         publication produced, got {:?}",
        published_report(&again)
    );
    assert_eq!(
        again.last_published_version,
        Some("1".to_string()),
        "case {case:?}: expected the retry to publish no further version, got {:?}",
        again.last_published_version
    );

    // The same token against other parameters: another revision of this policy, and
    // another policy entirely.
    let rows: Vec<(&str, CreateCurationPolicyVersionInput)> = vec![
        (
            "the same token with another revision token",
            publish_input(&created.id, &first.revision_id, Some(token)),
        ),
        (
            "the same token naming another policy",
            publish_input(&other.id, &other.revision_id, Some(token)),
        ),
    ];
    for (case, input) in rows {
        let (status, code, message) = publish_refusal(&wire, case, &input).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled 400, got ({status}, {code:?}, {message:?})"
        );
        assert!(
            message.contains("clientToken"),
            "case {case:?}: expected the message to name clientToken, got {message:?}"
        );
    }

    let case = "another token on the current revision";
    let second = publish(
        &wire,
        case,
        &publish_input(
            &created.id,
            &first.revision_id,
            Some("curation-policy-publish-token-2"),
        ),
    )
    .await;
    assert_eq!(
        second.last_published_version,
        Some("2".to_string()),
        "case {case:?}: expected the next version, got {:?}",
        second.last_published_version
    );
}

/// A publication is served while the version it would mint is one the resource can
/// report, and refused with the modelled quota error once it would not be.
///
/// The precondition is a policy standing at the last reportable version, which no
/// sequence of calls can climb to, so each row seeds the store the handlers read.
#[tokio::test]
async fn a_publication_past_the_last_reportable_version_exceeds_the_quota() {
    let wire = Wire::new();
    // `(the case, the newest version the policy already holds, the answer expected)`.
    let rows: Vec<(&str, u32, Option<u32>)> = vec![
        (
            "one publication below the last reportable version",
            MAX_VERSION - 1,
            Some(MAX_VERSION),
        ),
        (
            "a policy already at the last reportable version",
            MAX_VERSION,
            None,
        ),
    ];

    for (case, newest, served) in rows {
        let created = create(&wire, case, &create_input("policy-ceiling")).await;
        {
            let state = wire.store();
            let mut store = state.lock();
            let record = store
                .curation_policies
                .get_mut(&created.id)
                .unwrap_or_else(|| panic!("case {case:?}: the created policy is stored"));
            record.versions.insert(
                newest,
                context::state::PublishedCurationPolicy {
                    name: record.name.clone(),
                    description: record.description.clone(),
                    policy_document: record.policy_document.clone(),
                    auto_reject_after_seconds: record.auto_reject_after_seconds,
                    revision_id: record.revision_id.clone(),
                    published_at: SystemTime::now(),
                },
            );
        }

        let input = publish_input(&created.id, &created.revision_id, None);
        match served {
            Some(version) => {
                let published = publish(&wire, case, &input).await;
                assert_eq!(
                    published.last_published_version,
                    Some(version.to_string()),
                    "case {case:?}: expected version {version} to be published, got {:?}",
                    published.last_published_version
                );
            }
            None => {
                let (status, code, message) = publish_refusal(&wire, case, &input).await;
                let expected = format!(
                    "Curation policy {} already holds the maximum of {MAX_VERSION} \
                     published versions.",
                    created.id
                );
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (402, "ServiceQuotaExceededException", expected.as_str()),
                    "case {case:?}: expected the modelled 402 stating {expected:?}, got \
                     ({status}, {code:?}, {message:?})"
                );
                let read = get(&wire, case, &created.id, None).await;
                assert_eq!(
                    read.last_published_version,
                    Some(newest.to_string()),
                    "case {case:?}: expected the refused publication to leave the newest \
                     version where it was, got {:?}",
                    read.last_published_version
                );
            }
        }
    }
}
