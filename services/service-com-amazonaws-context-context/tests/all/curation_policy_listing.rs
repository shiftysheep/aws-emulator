// SPDX-License-Identifier: CC0-1.0

//! How `ListCurationPolicies` reports the stored curation policies.
//!
//! One rule, asserted over a table rather than over the one request a report cites:
//! the listing projects the SAME stored collection every `GetCurationPolicy` reads,
//! as summaries without the document, keeping only the policies the request's filters
//! admit — the status `status` names (both when it is omitted), never a DELETED
//! policy, and only the policies associated with `agentContextId` when one is given,
//! with an identifier that names no agent context of this account answered as an
//! empty page rather than an error. `maxResults` is an upper bound on a page and a
//! `nextToken` RESUMES where the previous page stopped, never restarting and never
//! repeating an entry; a token this listing did not mint names no position and is
//! refused.
//!
//! The rows differ along what the rule generalises over: the stored count and the
//! page size (each published bound of `maxResults`' `@range(min: 1, max: 100)`, one
//! value inside it, and the documented default), the status a policy stands in, which
//! filter the request carries, which identifier form names the agent context, and the
//! form of a token the listing never issued.

use std::collections::BTreeSet;

use service_common::page_tokens::AUTHENTICATOR_BYTES;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateCurationPolicyInput,
    CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, GetCurationPolicyInput, GetCurationPolicyOutput,
    ListCurationPoliciesInput, ListCurationPoliciesOutput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    GET_CURATION_POLICY_INPUT_SCHEMA, LIST_CURATION_POLICIES_INPUT_SCHEMA,
};

use crate::context_wire::{mapping, seconds, Wire, ACCOUNT, REGION};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document" of 1 to 5,120 characters.
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// The statuses `CurationPolicyStatusFilter` admits, which are also the statuses a
/// listed policy can stand in.
///
/// Source: `smithy_query(query="shape", shape="CurationPolicyStatusFilter")` —
/// `values: [DRAFT, ACTIVE]`, "Deleted policies are never listed."
const DRAFT: &str = "DRAFT";
const ACTIVE: &str = "ACTIVE";

/// `CurationPolicyStatus`' third value, which the filter does NOT admit: "The policy
/// is deleted. Nothing enforces it, and only GetCurationPolicy still returns it."
///
/// Source: `smithy_query(query="shape", shape="CurationPolicySummary")` — member
/// `status`.
const DELETED: &str = "DELETED";

/// An `AgentContextIdentifier` satisfying the member's pattern that names no agent
/// context of this account.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";

/// How many curation policies the paging rows walk. Small enough to keep the suite
/// fast, more than any single page size it asks for.
const STORED: usize = 5;

/// The page sizes the rows span: the two published bounds of `maxResults`'
/// `@range(min: 1, max: 100)`, one value inside it, and the documented default.
///
/// Source: `smithy_query(query="operation", operation="ListCurationPolicies")` —
/// input member `maxResults`, `range {min: 1, max: 100}`.
const PAGE_SIZES: &[Option<i32>] = &[Some(1), Some(2), Some(100), None];

/// A `CreateCurationPolicy` request carrying only the two `@required` members.
fn create_input(name: &str) -> CreateCurationPolicyInput {
    CreateCurationPolicyInput {
        name: name.to_string(),
        policy_document: POLICY_DOCUMENT.to_string(),
        ..Default::default()
    }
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

/// `CreateCurationPolicyVersion` on the working copy, which must be served: the one
/// call that moves a policy from DRAFT to ACTIVE.
async fn publish(
    wire: &Wire,
    case: &str,
    created: &CreateCurationPolicyOutput,
) -> CreateCurationPolicyVersionOutput {
    wire.served(
        case,
        "CreateCurationPolicyVersion",
        CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
        &CreateCurationPolicyVersionInput {
            curation_policy_id: created.id.clone(),
            revision_id: created.revision_id.clone(),
            client_token: None,
        },
        200,
    )
    .await
}

/// `GetCurationPolicy` on the working copy, which must be served.
async fn get(wire: &Wire, case: &str, curation_policy_id: &str) -> GetCurationPolicyOutput {
    wire.served(
        case,
        "GetCurationPolicy",
        GET_CURATION_POLICY_INPUT_SCHEMA,
        &GetCurationPolicyInput {
            curation_policy_id: curation_policy_id.to_string(),
            version: None,
        },
        200,
    )
    .await
}

/// One `ListCurationPolicies` page, which must be served.
async fn list(
    wire: &Wire,
    case: &str,
    input: &ListCurationPoliciesInput,
) -> ListCurationPoliciesOutput {
    wire.served(
        case,
        "ListCurationPolicies",
        LIST_CURATION_POLICIES_INPUT_SCHEMA,
        input,
        200,
    )
    .await
}

/// A request that filters on nothing.
fn every_policy() -> ListCurationPoliciesInput {
    ListCurationPoliciesInput::default()
}

/// The ids one page reports, in the order it reported them.
fn listed(page: &ListCurationPoliciesOutput) -> Vec<String> {
    page.items.iter().map(|item| item.id.clone()).collect()
}

/// The ids the whole listing reports under `input`, walked page by page.
async fn walked(wire: &Wire, case: &str, input: &ListCurationPoliciesInput) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut token = None;
    loop {
        let page = list(
            wire,
            case,
            &ListCurationPoliciesInput {
                next_token: token,
                ..input.clone()
            },
        )
        .await;
        for id in listed(&page) {
            assert!(
                seen.insert(id.clone()),
                "case {case:?}: the walk must report {id:?} once, got it twice"
            );
        }
        token = page.next_token;
        if token.is_none() {
            return seen;
        }
    }
}

#[tokio::test]
async fn an_empty_account_lists_no_curation_policy_and_hands_back_no_token() {
    let wire = Wire::new();
    let case = "no curation policy stored";
    let page = list(&wire, case, &every_policy()).await;
    assert_eq!(
        (page.items.len(), page.next_token),
        (0, None),
        "case {case:?}: expected the required items member present and empty with no \
         further page, got {:?}",
        page.items
    );
}

#[tokio::test]
async fn every_page_size_walks_the_whole_stored_collection_exactly_once() {
    let wire = Wire::new();
    let mut stored = BTreeSet::new();
    for index in 0..STORED {
        let created = create(&wire, "stored", &create_input(&format!("policy-{index}"))).await;
        stored.insert(created.id);
    }

    for page_size in PAGE_SIZES {
        let case = format!("maxResults {page_size:?}");
        let mut seen = Vec::new();
        let mut token = None;
        // A bound on the loop so a token that failed to advance cannot spin: every
        // page carries at least one entry here, so the walk cannot need more pages
        // than there are records.
        for _ in 0..=STORED {
            let page = list(
                &wire,
                &case,
                &ListCurationPoliciesInput {
                    max_results: *page_size,
                    next_token: token.clone(),
                    ..every_policy()
                },
            )
            .await;
            if let Some(limit) = page_size {
                assert!(
                    i32::try_from(page.items.len()).unwrap_or(i32::MAX) <= *limit,
                    "case {case:?}: a page holds at most maxResults entries, got {}",
                    page.items.len()
                );
            }
            seen.extend(listed(&page));
            token = page.next_token;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            token, None,
            "case {case:?}: expected the walk to end with no further token"
        );
        let unique: BTreeSet<String> = seen.iter().cloned().collect();
        assert_eq!(
            (seen.len(), unique.clone()),
            (STORED, stored.clone()),
            "case {case:?}: expected every stored policy exactly once, got {seen:?}"
        );
    }
}

/// Each listed entry is the summary of the stored resource a read of that policy
/// reports — the same identity, window, revision, timestamps and status — without the
/// `description` and `policyDocument` the summary omits.
#[tokio::test]
async fn a_listed_summary_reports_the_stored_resource() {
    let wire = Wire::new();
    // `(the case, the request, whether the policy is published)`.
    let rows: Vec<(&str, CreateCurationPolicyInput, bool)> = vec![
        (
            "a draft carrying only the required members",
            create_input("policy-plain"),
            false,
        ),
        (
            "a draft carrying a description and an auto-reject window",
            CreateCurationPolicyInput {
                description: Some("Holds entity renames for review".to_string()),
                // The smallest window `autoRejectAfterSeconds` documents: "Valid
                // range: 86,400 (1 day) to 15,552,000 (180 days)."
                auto_reject_after_seconds: Some(86_400),
                ..create_input("policy-described")
            },
            false,
        ),
        (
            "a policy with a published version",
            CreateCurationPolicyInput {
                // The largest window from the same sentence.
                auto_reject_after_seconds: Some(15_552_000),
                ..create_input("policy-published")
            },
            true,
        ),
    ];

    for (case, input, published) in rows {
        let created = create(&wire, case, &input).await;
        if published {
            publish(&wire, case, &created).await;
        }
        let read = get(&wire, case, &created.id).await;

        let page = list(&wire, case, &every_policy()).await;
        let item = page
            .items
            .iter()
            .find(|item| item.id == created.id)
            .unwrap_or_else(|| panic!("case {case:?}: {} must be listed", created.id));

        assert_eq!(
            (
                item.arn.as_str(),
                item.name.as_str(),
                item.status.as_str(),
                item.revision_id.as_str(),
                item.last_published_version.clone(),
                item.auto_reject_after_seconds,
            ),
            (
                read.arn.as_str(),
                read.name.as_str(),
                read.status.as_str(),
                read.revision_id.as_str(),
                read.last_published_version.clone(),
                read.auto_reject_after_seconds,
            ),
            "case {case:?}: expected the summary to report the stored resource {read:?}, \
             got {item:?}"
        );
        assert_eq!(
            (seconds(item.created_at), seconds(item.updated_at)),
            (seconds(read.created_at), seconds(read.updated_at)),
            "case {case:?}: expected the stored timestamps, got ({:?}, {:?})",
            seconds(item.created_at),
            seconds(item.updated_at)
        );
        assert_eq!(
            item.arn,
            format!("arn:aws:context:{REGION}:{ACCOUNT}:curation-policy/{}", item.id),
            "case {case:?}: expected the ARN of this account's policy, got {:?}",
            item.arn
        );
        assert_eq!(
            item.status,
            if published { ACTIVE } else { DRAFT },
            "case {case:?}: expected the stored status, got {:?}",
            item.status
        );
    }
}

/// `status` keeps only the policies standing in the status it names; omitting it
/// reports both.
#[tokio::test]
async fn the_status_filter_keeps_only_the_policies_in_that_status() {
    let wire = Wire::new();
    let drafts = {
        let mut ids = BTreeSet::new();
        for index in 0..2 {
            let created = create(
                &wire,
                "a draft",
                &create_input(&format!("policy-draft-{index}")),
            )
            .await;
            ids.insert(created.id);
        }
        ids
    };
    let published = {
        let mut ids = BTreeSet::new();
        for index in 0..3 {
            let created = create(
                &wire,
                "a published policy",
                &create_input(&format!("policy-active-{index}")),
            )
            .await;
            publish(&wire, "a published policy", &created).await;
            ids.insert(created.id);
        }
        ids
    };
    let everything: BTreeSet<String> = drafts.union(&published).cloned().collect();

    // The rows span every value the filter admits, plus the absent member.
    let rows: Vec<(&str, Option<&str>, BTreeSet<String>)> = vec![
        ("no status filter", None, everything),
        ("status DRAFT", Some(DRAFT), drafts),
        ("status ACTIVE", Some(ACTIVE), published),
    ];

    for (case, status, expected) in rows {
        // A page size below the expected count, so the filter is proven over a walk
        // rather than over one page.
        let actual = walked(
            &wire,
            case,
            &ListCurationPoliciesInput {
                status: status.map(str::to_string),
                max_results: Some(2),
                ..every_policy()
            },
        )
        .await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the listing to report {expected:?}, got {actual:?}"
        );
    }
}

/// A DELETED policy is never listed, whichever filter the request carries — the
/// status is "Nothing enforces it, and only GetCurationPolicy still returns it", and
/// `CurationPolicyStatusFilter` has no value that names it.
///
/// The precondition is a policy standing in that terminal status, so the row seeds
/// the store the handlers read.
#[tokio::test]
async fn a_deleted_policy_is_never_listed() {
    let wire = Wire::new();
    let kept = create(&wire, "a policy that stays", &create_input("policy-kept")).await;
    let gone = create(&wire, "a policy that is deleted", &create_input("policy-gone")).await;
    {
        let state = wire.store();
        let mut store = state.lock();
        let record = store
            .curation_policies
            .get_mut(&gone.id)
            .unwrap_or_else(|| panic!("the created policy is stored"));
        record.status = DELETED.to_string();
    }

    for (case, status) in [
        ("no status filter", None),
        ("status DRAFT", Some(DRAFT)),
        ("status ACTIVE", Some(ACTIVE)),
    ] {
        let listed = walked(
            &wire,
            case,
            &ListCurationPoliciesInput {
                status: status.map(str::to_string),
                ..every_policy()
            },
        )
        .await;
        assert!(
            !listed.contains(&gone.id),
            "case {case:?}: expected the deleted policy {:?} to be absent, got {listed:?}",
            gone.id
        );
    }

    // The policy that was not deleted is still reported, so the rule above hides the
    // deleted record rather than the collection.
    let case = "the policy that stays";
    let listed = walked(&wire, case, &every_policy()).await;
    assert_eq!(
        listed,
        BTreeSet::from([kept.id.clone()]),
        "case {case:?}: expected only {:?}, got {listed:?}",
        kept.id
    );

    // And a read of the deleted policy still answers for it.
    let read = get(&wire, "a read of the deleted policy", &gone.id).await;
    assert_eq!(
        read.status, DELETED,
        "case \"a read of the deleted policy\": expected {DELETED}, got {:?}",
        read.status
    );
}

/// `agentContextId` keeps only the policies that agent context is associated with,
/// by either identifier form the member takes, while an identifier naming no agent
/// context of this account is an empty page rather than an error.
#[tokio::test]
async fn the_agent_context_filter_lists_only_that_agent_contexts_policies() {
    let wire = Wire::new();
    let connection = wire.create_connection("shared source", "shared-source").await;

    let associated = create(&wire, "an associated policy", &create_input("policy-bound")).await;
    let other = create(&wire, "another policy", &create_input("policy-unbound")).await;

    let context_with: CreateAgentContextOutput = wire
        .served(
            "an agent context with a policy",
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some("bound-context".to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                curation_policy_ids: Some(vec![associated.id.clone()]),
                ..Default::default()
            },
            200,
        )
        .await;
    let context_without: CreateAgentContextOutput = wire
        .served(
            "an agent context with no policy",
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some("unbound-context".to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            200,
        )
        .await;

    let bound = BTreeSet::from([associated.id.clone()]);
    let rows: Vec<(&str, Option<String>, BTreeSet<String>)> = vec![
        (
            "no agentContextId",
            None,
            BTreeSet::from([associated.id.clone(), other.id.clone()]),
        ),
        (
            "the agent context by its id",
            Some(context_with.id.clone()),
            bound.clone(),
        ),
        (
            "the agent context by its ARN",
            Some(format!(
                "arn:aws:context:{REGION}:{ACCOUNT}:agent-context/{}",
                context_with.id
            )),
            bound,
        ),
        (
            "an agent context associated with no policy",
            Some(context_without.id.clone()),
            BTreeSet::new(),
        ),
        (
            "an agent context this account does not hold",
            Some(ABSENT_AGENT_CONTEXT.to_string()),
            BTreeSet::new(),
        ),
    ];

    for (case, agent_context_id, expected) in rows {
        let input = ListCurationPoliciesInput {
            agent_context_id: agent_context_id.clone(),
            ..every_policy()
        };
        let page = list(&wire, case, &input).await;
        assert_eq!(
            page.next_token, None,
            "case {case:?}: expected the whole filtered listing in one page, got a token"
        );
        let actual: BTreeSet<String> = listed(&page).into_iter().collect();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the listing to report {expected:?}, got {actual:?}"
        );
    }
}

/// A `nextToken` this listing did not mint names no position to resume from, and is
/// refused rather than served as a first page — including a token another listing of
/// the same store really issued.
#[tokio::test]
async fn a_token_this_listing_did_not_mint_is_refused() {
    let wire = Wire::new();
    // Something IS stored, so a token that was honoured would be served a page: the
    // refusal cannot be mistaken for an empty account.
    for index in 0..2 {
        create(
            &wire,
            "stored",
            &create_input(&format!("policy-forged-{index}")),
        )
        .await;
    }

    // A value with exactly the SHAPE of a minted token, carrying a cursor this
    // listing really issues behind an authenticator the caller made up.
    let shaped = |authenticator: u8, cursor: &str| {
        let mut bytes = vec![authenticator; AUTHENTICATOR_BYTES];
        bytes.extend_from_slice(cursor.as_bytes());
        ::aws_smithy_types::base64::encode(bytes)
    };
    // The token the AGENT CONTEXT listing of this same store minted: authentic, but
    // a position in another collection.
    let connection = wire.create_connection("shared source", "shared-source").await;
    for index in 0..2 {
        let _: CreateAgentContextOutput = wire
            .served(
                "stored",
                "CreateAgentContext",
                CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
                &CreateAgentContextInput {
                    name: Some(format!("other-collection-{index}")),
                    connection_mappings: vec![mapping(&connection.id)],
                    ..Default::default()
                },
                200,
            )
            .await;
    }
    let foreign = wire
        .list_agent_contexts("another collection's token", Some(1), None)
        .await
        .next_token
        .unwrap_or_else(|| panic!("the agent context listing must offer a further page"));

    let rows: Vec<(&str, String)> = vec![
        ("not a token at all", "next-page".to_string()),
        ("the longest token", "a".repeat(4096)),
        (
            "base64 too short to carry an authenticator",
            ::aws_smithy_types::base64::encode([0_u8; 8]),
        ),
        (
            "a minted token's shape over a real cursor",
            shaped(0, "curation-policies:0:1"),
        ),
        ("another collection's token", foreign),
    ];

    for (case, token) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "ListCurationPolicies",
                LIST_CURATION_POLICIES_INPUT_SCHEMA,
                &ListCurationPoliciesInput {
                    next_token: Some(token.clone()),
                    ..every_policy()
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                "The nextToken value is not a pagination cursor this operation issued."
            ),
            "case {case:?}: expected the modelled 400, got ({status}, {code:?}, {message:?})"
        );
    }

    // And the token this listing DID mint resumes the walk, so the rule above refuses
    // the forged values rather than every value.
    let case = "the minted token";
    let first = list(
        &wire,
        case,
        &ListCurationPoliciesInput {
            max_results: Some(1),
            ..every_policy()
        },
    )
    .await;
    let minted = first
        .next_token
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a further page must be offered"));
    let second = list(
        &wire,
        case,
        &ListCurationPoliciesInput {
            max_results: Some(1),
            next_token: Some(minted),
            ..every_policy()
        },
    )
    .await;
    assert_eq!(
        second.items.len(),
        1,
        "case {case:?}: expected the minted token to resume the walk, got {:?}",
        second.items
    );
    assert_ne!(
        listed(&second),
        listed(&first),
        "case {case:?}: expected the second page to resume rather than restart"
    );
}
