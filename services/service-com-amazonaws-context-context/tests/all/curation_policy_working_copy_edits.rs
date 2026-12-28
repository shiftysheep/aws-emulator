// SPDX-License-Identifier: CC0-1.0

//! The ONE revision gate both writes of a curation policy's working copy pass.
//!
//! `UpdateCurationPolicy` and `CreateCurationPolicyVersion` each write the working copy,
//! and `revisionId` is "An opaque revision token for the working copy … The update
//! applies only if the token still matches the current working copy". So the gate is a
//! single compare-and-set over BOTH of them: whichever write advanced the token last,
//! the other is admitted only by the token the working copy now carries, is refused with
//! the modelled 409 `ConflictException` naming the token it presented when it is not,
//! and a refused write leaves the resource exactly as it stood — no version published,
//! no member edited.
//!
//! The suites beside this one assert each write against a token IT advanced
//! (`curation_policy_editing`, `curation_policy_publication`); the rows here differ
//! along the pair, so each write is also asserted against a token the OTHER write
//! advanced — which is the case a caller meets when it reads a policy, another writer
//! edits it, and it then publishes what it read.

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateCurationPolicyInput, CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    GetCurationPolicyInput, GetCurationPolicyOutput, UpdateCurationPolicyInput,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    GET_CURATION_POLICY_INPUT_SCHEMA, UPDATE_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{Wire, SUCCESS};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document".
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// One write of the working copy, as the gate sees both of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    /// `UpdateCurationPolicy`: "Updates a curation policy's working copy."
    Edit,
    /// `CreateCurationPolicyVersion`: "Publishes a curation policy's working copy as a
    /// new, immutable version."
    Publish,
}

impl Write {
    /// The operation this write calls.
    fn operation(self) -> &'static str {
        match self {
            Self::Edit => "UpdateCurationPolicy",
            Self::Publish => "CreateCurationPolicyVersion",
        }
    }
}

/// The members of a curation policy a read reports that a refused write must not have
/// moved.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    status: String,
    revision_id: String,
    last_published_version: Option<String>,
    name: String,
    description: Option<String>,
    policy_document: String,
}

fn read_report(read: &GetCurationPolicyOutput) -> Reported {
    Reported {
        status: read.status.clone(),
        revision_id: read.revision_id.clone(),
        last_published_version: read.last_published_version.clone(),
        name: read.name.clone(),
        description: read.description.clone(),
        policy_document: read.policy_document.clone(),
    }
}

/// A curation policy of this account, carrying only the two `@required` members.
async fn create(wire: &Wire, case: &str, name: &str) -> CreateCurationPolicyOutput {
    wire.served(
        case,
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        &CreateCurationPolicyInput {
            name: name.to_string(),
            policy_document: POLICY_DOCUMENT.to_string(),
            ..Default::default()
        },
        SUCCESS,
    )
    .await
}

/// `GetCurationPolicy` on the working copy: where a caller takes the token it later
/// presents, and how every assertion below reads the resource back.
async fn get(wire: &Wire, case: &str, curation_policy_id: &str) -> GetCurationPolicyOutput {
    wire.served(
        case,
        "GetCurationPolicy",
        GET_CURATION_POLICY_INPUT_SCHEMA,
        &GetCurationPolicyInput {
            curation_policy_id: curation_policy_id.to_string(),
            version: None,
        },
        SUCCESS,
    )
    .await
}

/// Perform `write` against `revision`, which must be SERVED.
async fn write_served(
    wire: &Wire,
    case: &str,
    write: Write,
    curation_policy_id: &str,
    revision: &str,
) {
    let (status, body) = match write {
        Write::Edit => {
            wire.call(
                write.operation(),
                UPDATE_CURATION_POLICY_INPUT_SCHEMA,
                &UpdateCurationPolicyInput {
                    curation_policy_id: curation_policy_id.to_string(),
                    revision_id: revision.to_string(),
                    description: Some("an edit admitted by the current token".to_string()),
                    ..Default::default()
                },
            )
            .await
        }
        Write::Publish => {
            wire.call(
                write.operation(),
                CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
                &CreateCurationPolicyVersionInput {
                    curation_policy_id: curation_policy_id.to_string(),
                    revision_id: revision.to_string(),
                    client_token: None,
                },
            )
            .await
        }
    };
    assert_eq!(
        status,
        SUCCESS,
        "case {case:?}: expected {} to be served against the working copy's current \
         token, got {status}: {:?}",
        write.operation(),
        String::from_utf8_lossy(&body)
    );
}

/// Perform `write` against `revision`, which must be REFUSED, as its status, error code
/// and message.
async fn write_refused(
    wire: &Wire,
    case: &str,
    write: Write,
    curation_policy_id: &str,
    revision: &str,
) -> (u16, String, String) {
    match write {
        Write::Edit => {
            wire.refused(
                case,
                write.operation(),
                UPDATE_CURATION_POLICY_INPUT_SCHEMA,
                &UpdateCurationPolicyInput {
                    curation_policy_id: curation_policy_id.to_string(),
                    revision_id: revision.to_string(),
                    description: Some("an edit on a token the working copy moved past".to_string()),
                    ..Default::default()
                },
            )
            .await
        }
        Write::Publish => {
            wire.refused(
                case,
                write.operation(),
                CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
                &CreateCurationPolicyVersionInput {
                    curation_policy_id: curation_policy_id.to_string(),
                    revision_id: revision.to_string(),
                    client_token: None,
                },
            )
            .await
        }
    }
}

/// Either write refuses a token the OTHER write advanced past, states the modelled 409
/// for it, and leaves the resource as that write left it — while the token the working
/// copy now carries still admits it.
#[tokio::test]
async fn a_token_either_write_advanced_refuses_the_other() {
    let wire = Wire::new();
    // `(the write that advances the token, the write that then presents the stale one)`.
    let rows: Vec<(Write, Write)> = vec![
        (Write::Edit, Write::Publish),
        (Write::Publish, Write::Edit),
        (Write::Edit, Write::Edit),
        (Write::Publish, Write::Publish),
    ];

    for (index, (advancing, refused)) in rows.into_iter().enumerate() {
        let case = format!(
            "{} advances the token, {} then presents the one read before it",
            advancing.operation(),
            refused.operation()
        );
        let created = create(&wire, &case, &format!("policy-revision-gate-{index}")).await;

        // The token the caller holds is the one its read reported.
        let held = get(&wire, &case, &created.id).await.revision_id;
        write_served(&wire, &case, advancing, &created.id, &held).await;

        // What the advancing write left behind: the state the refused write must not
        // change, and the token that now admits a write.
        let settled = get(&wire, &case, &created.id).await;
        let current = settled.revision_id.clone();
        assert_ne!(
            current, held,
            "case {case:?}: expected {} to advance the working copy's token, got {held:?} \
             twice",
            advancing.operation()
        );

        let (status, code, message) =
            write_refused(&wire, &case, refused, &created.id, &held).await;
        let expected = format!(
            "Revision conflict on policy {} (expected revisionId={held})",
            created.id
        );
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (409, "ConflictException", expected.as_str()),
            "case {case:?}: expected {} to refuse the stale token with the modelled 409 \
             stating {expected:?}, got ({status}, {code:?}, {message:?})",
            refused.operation()
        );

        // Nothing the refused write asked for happened: no version was published and no
        // member was edited.
        let after = get(&wire, &case, &created.id).await;
        assert_eq!(
            read_report(&after),
            read_report(&settled),
            "case {case:?}: expected the refused {} to leave the policy as {} left it \
             ({:?}), got {:?}",
            refused.operation(),
            advancing.operation(),
            read_report(&settled),
            read_report(&after)
        );

        // The token the working copy now carries is the only thing that was in the way.
        write_served(&wire, &case, refused, &created.id, &current).await;
        let served = get(&wire, &case, &created.id).await;
        assert_ne!(
            served.revision_id, current,
            "case {case:?}: expected the admitted {} to advance the token in its turn, \
             got {current:?} twice",
            refused.operation()
        );
    }
}
