// SPDX-License-Identifier: CC0-1.0

//! What `StartAutomatedReasoningPolicyBuildWorkflow` validates about a start BEFORE it
//! schedules anything, over the same `MultiServiceRouter` the emulator boots.
//!
//! The rule under test, asserted over a SET of inputs rather than over one recorded request:
//! **a build workflow is started only from content it can be BUILT FROM, and a start that
//! carries none is refused with the modelled `ValidationException` (HTTP 400) having created
//! no workflow at all.** `sourceContent` is `@required` and holds the content "to be processed
//! in the build workflow"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowSource")`), so:
//!
//! 1. a build whose work is DEFINED OVER a policy's logic needs that logic to be there — a
//!    fidelity report "can either analyze new documents or update an existing fidelity report
//!    with a new policy definition"
//!    (`smithy_query(query="shape",shape="AutomatedReasoningPolicyGenerateFidelityReportContent")`),
//!    a report ABOUT a policy — and a definition declaring no type, no variable and no rule
//!    carries no logic at all;
//! 2. a build built FROM the definition the request carries needs the request to state one: an
//!    IMPORT builds the policy from that document, and an iterative refinement "uses generative
//!    AI to automatically make changes to the policy based on test results and the optional
//!    feedback provided"
//!    (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`), so
//!    the definition it changes is part of what the start submits — while the kinds the model
//!    names no form for and whose work is defined over the policy ITSELF are started from the
//!    policy, so no source is wrong for them;
//! 3. a definition document SUBMITTED TO A BUILD as the content it runs on, stating a format
//!    version whose MAJOR number is not the one every read of a definition states (the member's
//!    own modelled `@default`, `"1"`:
//!    `smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`), is no document
//!    this service can read, which it says in its own words ([`UNRECOGNIZED_VERSION`]);
//! 4. the annotations a REPAIR carries are the corrections it applies, and `ingestContent` is
//!    "an operation to process and incorporate new content into the policy, extracting
//!    additional rules and concepts"
//!    (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotation")`) — the work of a
//!    document ingestion rather than of a repair, so a repair carrying one is refused in the
//!    sentence that NAMES the offending annotation ([`unsupported_annotation`]), the member
//!    the request stated it under.
//!
//! The refusal of a source the workflow type cannot be built from is the sentence Amazon
//! Bedrock words that validation with ([`INVALID_CONTENT`]), entirely fixed text, while an
//! annotation policy repair does not perform is refused in a sentence naming that annotation
//! ([`unsupported_annotation`]); a request the MODEL refuses first — a union variant's own
//! `@required`
//! member left out — keeps the constraint envelope, whose member path names every member on the
//! way to the absent one, the union variant the traversal crossed included
//! ([`absent_member_envelope`]).
//!
//! Which form of content each kind is built from is `..._source_content.rs`'s table; this suite
//! is about what a start carrying that form still has to bring with it. The requests go through
//! `crate::support` — the ONE harness every suite in this crate drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply};

/// The sentence Amazon Bedrock refuses a start whose source content is not content its
/// workflow type can be built from with — wholly fixed text.
const INVALID_CONTENT: &str = "Invalid content for workflow type.";

/// The sentence Amazon Bedrock refuses a repair carrying an annotation it does not perform
/// with: the offending `AutomatedReasoningPolicyAnnotation` member, as the request stated it,
/// and the fixed text naming the work it is not an annotation of.
fn unsupported_annotation(member: &str) -> String {
    format!("{member} is not a supported annotation type for policy repair")
}

/// The sentence Amazon Bedrock refuses a policy definition document stating a format version it
/// does not publish with — wholly fixed text, carrying neither the token the request spelled nor
/// the one the service publishes.
const UNRECOGNIZED_VERSION: &str = "Unrecognized version";

/// A source document's bytes on the wire: `AutomatedReasoningPolicyBuildDocumentBlob` is a
/// `blob`, which this protocol carries base64-encoded — this is `policy rules`.
const DOCUMENT_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// Every `AutomatedReasoningPolicyBuildWorkflowType` the enum admits
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowType")`).
const WORKFLOW_TYPES: [&str; 7] = [
    "INGEST_CONTENT",
    "REFINE_POLICY",
    "IMPORT_POLICY",
    "GENERATE_FIDELITY_REPORT",
    "GENERATE_POLICY_SCENARIOS",
    "RESOLVE_POLICY_AMBIGUITIES",
    "ITERATIVELY_REFINE_POLICY",
];

/// The definition format version every read of a definition states: the
/// `AutomatedReasoningPolicyDefinition$version` member's own modelled `@default`.
const DEFINITION_FORMAT_VERSION: &str = "1";

/// The workflow types the model names no content form for AND whose work is defined over the
/// POLICY ITSELF rather than over content the request brings: a start of one is served whatever
/// its source carries, the empty source included.
const BUILT_FROM_THE_POLICY_ITSELF: [&str; 2] =
    ["GENERATE_POLICY_SCENARIOS", "RESOLVE_POLICY_AMBIGUITIES"];

/// One source document, as `AutomatedReasoningPolicyBuildWorkflowDocument` spells it.
fn document(name: &str) -> Value {
    json!({
        "document": DOCUMENT_BLOB,
        "documentContentType": "txt",
        "documentName": name,
    })
}

/// A policy definition DECLARING logic: one rule over one variable of a custom type, written
/// as the definition shapes admit (`AutomatedReasoningPolicyDefinitionRule$id` is
/// `^[A-Z][0-9A-Z]{11}$`, a name `^\p{L}[\p{L}\p{M}0-9_]*( [\p{L}\p{M}0-9_]+)*$`).
fn definition_with_logic(version: &str) -> Value {
    json!({
        "version": version,
        "types": [{
            "name": "Window",
            "description": "the return window a claim is about",
            "values": [{ "value": "Open" }, { "value": "Closed" }],
        }],
        "variables": [{
            "name": "returnWindow",
            "type": "Window",
            "description": "the window the claim falls in",
        }],
        "rules": [{ "id": "R00000000001", "expression": "returnWindow == Open" }],
    })
}

/// A policy definition declaring NOTHING: the empty document, which a build defined over a
/// policy's logic has nothing to run on.
fn empty_definition() -> Value {
    json!({ "version": DEFINITION_FORMAT_VERSION, "types": [], "variables": [], "rules": [] })
}

/// The `workflowContent` form the kind `workflow_type` is built from, filled as its own shape
/// requires; `None` for a type the model names no form for.
fn own_form(workflow_type: &str) -> Option<Value> {
    match workflow_type {
        "INGEST_CONTENT" => Some(json!({ "documents": [document("returns.txt")] })),
        "REFINE_POLICY" => Some(json!({
            "policyRepairAssets": {
                "annotations": [{ "addRule": { "expression": "returnWindow == Open" } }],
            },
        })),
        "GENERATE_FIDELITY_REPORT" => Some(json!({
            "generateFidelityReportContent": { "documents": [document("fidelity.txt")] },
        })),
        "ITERATIVELY_REFINE_POLICY" => Some(json!({
            "iterativeRefinementContent": {
                "documents": [document("refine.txt")],
                "feedback": "tighten the rules",
            },
        })),
        _ => None,
    }
}

/// `CreateAutomatedReasoningPolicy`, with `policy_definition` as the draft the policy is
/// created with; hands back the `policyArn` it minted.
async fn policy(emu: &Emulator, name: &str, policy_definition: Option<Value>) -> String {
    let mut body = json!({ "name": name });
    if let Some(definition) = policy_definition {
        body["policyDefinition"] = definition;
    }
    let created = emu
        .call("POST", "/automated-reasoning-policies", Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// One `POST /automated-reasoning-policies/{policyArn}/build-workflows/{type}/start`.
async fn start(emu: &Emulator, policy_arn: &str, workflow_type: &str, source: Value) -> Reply {
    emu.call(
        "POST",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{workflow_type}/start",
            label(policy_arn)
        ),
        Some(source),
    )
    .await
}

/// How many build workflows `ListAutomatedReasoningPolicyBuildWorkflows` reports for a policy.
async fn held_workflows(emu: &Emulator, case: &str, policy_arn: &str) -> usize {
    let listed = emu
        .call(
            "GET",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows",
                label(policy_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the listing must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .get("automatedReasoningPolicyBuildWorkflowSummaries")
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// Assert `reply` is the refusal `expected` words, and that the policy it addressed holds no
/// workflow because of it.
async fn assert_refused_with(
    emu: &Emulator,
    case: &str,
    policy_arn: &str,
    reply: &Reply,
    expected: &str,
) {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.get("message"),
        json!(expected),
        "case {case:?}: expected the message {expected:?}, got {:?}",
        reply.body
    );
    assert_eq!(
        held_workflows(emu, case, policy_arn).await,
        0,
        "case {case:?}: a refused start must leave the policy holding no workflow"
    );
}

/// Assert `reply` is the refusal a start the build could not run answers with, and that the
/// policy it addressed holds no workflow because of it.
async fn assert_started_nothing(emu: &Emulator, case: &str, policy_arn: &str, reply: &Reply) {
    assert_refused_with(emu, case, policy_arn, reply, INVALID_CONTENT).await;
}

/// Assert `reply` accepted the start, and that the policy then holds exactly that workflow.
async fn assert_started(emu: &Emulator, case: &str, policy_arn: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the start must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        held_workflows(emu, case, policy_arn).await,
        1,
        "case {case:?}: the accepted start must leave the policy holding its workflow"
    );
}

// ---------------------------------------------------------------------------------------
// 1. A source carrying no content at all: refused for every kind that is built from content
//    the request brings, accepted for the kinds built from the policy itself.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_start_whose_source_carries_no_content_at_all_is_weighed_by_its_kind() {
    let emu = emulator();

    // Rows differ along the workflow type AND along what the policy itself holds: a kind built
    // from content the REQUEST brings is refused even where the policy has a definition a build
    // of that kind could have run on, and a kind built from the policy itself is started from
    // it whatever the source carries.
    for (index, workflow_type) in WORKFLOW_TYPES.iter().enumerate() {
        for (draft_case, draft) in [
            ("a policy with no definition", None),
            (
                "a policy whose draft declares logic",
                Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
            ),
        ] {
            let case = format!("{workflow_type} on {draft_case}");
            let policy_arn = policy(
                &emu,
                &format!("empty source {index} {draft_case}"),
                draft.clone(),
            )
            .await;
            let reply = start(&emu, &policy_arn, workflow_type, json!({})).await;
            if BUILT_FROM_THE_POLICY_ITSELF.contains(workflow_type) {
                assert_started(&emu, &case, &policy_arn, &reply).await;
            } else {
                assert_started_nothing(&emu, &case, &policy_arn, &reply).await;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// 2. A build defined over the policy's logic needs that logic to be there.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_build_defined_over_the_policys_logic_is_refused_without_a_definition() {
    let emu = emulator();

    // The kind whose work is defined over a policy's LOGIC, started from its own form of
    // content — so a row is refused for the DEFINITION and not for the form.
    for workflow_type in ["GENERATE_FIDELITY_REPORT"] {
        let form = own_form(workflow_type).expect("the model names this kind's content form");

        // Rows differ along where a definition could have come from and what it declares.
        let rows: Vec<(&str, Option<Value>, Option<Value>, bool)> = vec![
            ("no definition anywhere", None, None, false),
            (
                "an empty definition on the policy",
                Some(empty_definition()),
                None,
                false,
            ),
            (
                "an empty definition in the request",
                None,
                Some(empty_definition()),
                false,
            ),
            (
                "the policy's draft declares logic",
                Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
                None,
                true,
            ),
            (
                "the request carries a definition declaring logic",
                None,
                Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
                true,
            ),
            (
                "an empty draft and a definition in the request",
                Some(empty_definition()),
                Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
                true,
            ),
        ];

        for (index, (row, draft, carried, accepted)) in rows.into_iter().enumerate() {
            let case = format!("{workflow_type} with {row}");
            let policy_arn = policy(
                &emu,
                &format!("definition-backed {workflow_type} {index}"),
                draft,
            )
            .await;
            let mut source = json!({ "workflowContent": form.clone() });
            if let Some(definition) = carried {
                source["policyDefinition"] = definition;
            }
            let reply = start(&emu, &policy_arn, workflow_type, source).await;
            if accepted {
                assert_started(&emu, &case, &policy_arn, &reply).await;
            } else {
                assert_started_nothing(&emu, &case, &policy_arn, &reply).await;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// 3. A build built from the definition the request carries.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_build_built_from_the_requests_definition_is_refused_without_one() {
    let emu = emulator();

    // The two kinds built FROM the definition the request carries, each started from its own
    // form of content where the model names one — so a row is refused for the DEFINITION and
    // not for the form. Rows differ along where the definition sits: the policy's own draft is
    // not what these builds run on, so a draft declaring logic does not stand in for it.
    for workflow_type in ["IMPORT_POLICY", "ITERATIVELY_REFINE_POLICY"] {
        let rows: Vec<(&str, Option<Value>, bool, bool)> = vec![
            ("no definition anywhere", None, false, false),
            (
                "the policy's draft declares logic",
                Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
                false,
                false,
            ),
            ("a definition in the request", None, true, true),
            (
                "a definition in the request beside a draft",
                Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
                true,
                true,
            ),
        ];

        for (index, (row, draft, carries, accepted)) in rows.into_iter().enumerate() {
            let case = format!("{workflow_type} with {row}");
            let policy_arn = policy(
                &emu,
                &format!("request-definition {workflow_type} {index}"),
                draft,
            )
            .await;
            let mut source = match own_form(workflow_type) {
                Some(form) => json!({ "workflowContent": form }),
                None => json!({}),
            };
            if carries {
                source["policyDefinition"] = definition_with_logic(DEFINITION_FORMAT_VERSION);
            }
            let reply = start(&emu, &policy_arn, workflow_type, source).await;
            if accepted {
                assert_started(&emu, &case, &policy_arn, &reply).await;
            } else {
                assert_started_nothing(&emu, &case, &policy_arn, &reply).await;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// 4. A definition document this service cannot read.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_definition_format_version_this_service_does_not_publish_is_not_read() {
    let emu = emulator();

    // Rows differ along the format token the document states: the one this service publishes,
    // the same major version with a minor component behind it, the neighbouring major numbers,
    // and a token that is no number at all.
    let rows: [(&str, &str, bool); 6] = [
        ("the format version this service publishes", "1", true),
        ("the same major version, with a minor", "1.0", true),
        ("a later minor of the same major version", "1.2", true),
        ("the next whole version", "2", false),
        ("a two-digit version", "10", false),
        ("a token that is no version at all", "draft", false),
    ];

    for (index, (case, version, accepted)) in rows.iter().enumerate() {
        // The START that imports the document: the definition is the content the build runs
        // on, so an unreadable one is refused before anything is scheduled.
        let policy_arn = policy(&emu, &format!("imported policy {index}"), None).await;
        let reply = start(
            &emu,
            &policy_arn,
            "IMPORT_POLICY",
            json!({ "policyDefinition": definition_with_logic(version) }),
        )
        .await;
        if *accepted {
            assert_started(&emu, case, &policy_arn, &reply).await;
        } else {
            assert_refused_with(&emu, case, &policy_arn, &reply, UNRECOGNIZED_VERSION).await;
        }

        // The same document submitted as a policy's DRAFT is NOT held to this: the corpus
        // records a draft written under another token, so the question is asked where the
        // document is what a build RUNS ON.
        let created = emu
            .call(
                "POST",
                "/automated-reasoning-policies",
                Some(json!({
                    "name": format!("versioned definition {index}"),
                    "policyDefinition": definition_with_logic(version),
                })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must answer 200 for a draft under any token, got {} {:?}",
            created.status, created.body
        );
    }
}

// ---------------------------------------------------------------------------------------
// 5. A repair carries repairs.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_repair_carrying_an_ingest_content_annotation_is_refused() {
    let emu = emulator();

    // Rows differ along the corrections the repair carries: the operations that repair the
    // policy's rules, variables and types are accepted — the annotation member the request
    // states them under is read off the union's members
    // (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotation")`) — and the one
    // that INGESTS content is not, alone and in either order beside repairs. A refused row
    // states which annotation the service rejected, so the row carries that member name.
    let ingest = json!({
        "ingestContent": { "content": "returns close thirty days after receipt" },
    });
    let add_rule = json!({ "addRule": { "expression": "returnWindow == Open" } });
    let delete_rule = json!({ "deleteRule": { "ruleId": "R00000000001" } });
    let add_variable = json!({
        "addVariable": {
            "name": "returnWindow",
            "type": "RETURN_WINDOW",
            "description": "whether the return window is open",
        },
    });
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        ("one repair", json!([add_rule.clone()]), None),
        (
            "several repairs",
            json!([add_rule.clone(), delete_rule.clone()]),
            None,
        ),
        (
            "a repair of the policy's variables",
            json!([add_variable.clone()]),
            None,
        ),
        (
            "the empty set the list's minimum admits",
            json!([]),
            None,
        ),
        (
            "an ingest-content annotation alone",
            json!([ingest.clone()]),
            Some("ingestContent"),
        ),
        (
            "an ingest-content annotation beside a repair",
            json!([add_rule.clone(), ingest.clone()]),
            Some("ingestContent"),
        ),
        (
            "an ingest-content annotation ahead of a repair",
            json!([ingest.clone(), delete_rule.clone()]),
            Some("ingestContent"),
        ),
        (
            "an ingest-content annotation between two repairs",
            json!([add_variable.clone(), ingest.clone(), delete_rule.clone()]),
            Some("ingestContent"),
        ),
    ];

    for (index, (case, annotations, offending)) in rows.into_iter().enumerate() {
        let policy_arn = policy(
            &emu,
            &format!("repaired policy {index}"),
            Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
        )
        .await;
        let reply = start(
            &emu,
            &policy_arn,
            "REFINE_POLICY",
            json!({
                "workflowContent": { "policyRepairAssets": { "annotations": annotations } },
            }),
        )
        .await;
        match offending {
            None => assert_started(&emu, case, &policy_arn, &reply).await,
            Some(member) => {
                assert_refused_with(
                    &emu,
                    case,
                    &policy_arn,
                    &reply,
                    &unsupported_annotation(member),
                )
                .await;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// 6. A member the MODEL requires, left out of the union member the request supplied.
// ---------------------------------------------------------------------------------------

/// The envelope Amazon Bedrock refuses a request whose required member is absent with: the
/// member's DOTTED PATH from the operation's input inwards — every member on the way to it,
/// the union variant the traversal crossed included — and the requirement it failed. This
/// operation is one the service states its clauses by POSITION ALONE, so the value slot carries
/// nothing (`src/service/validation.rs` rules 2 and 2a).
fn absent_member_envelope(member_path: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         Member must not be null"
    )
}

#[tokio::test]
async fn an_absent_required_member_names_the_union_member_the_request_supplied() {
    let emu = emulator();

    // Rows differ along WHICH union member the request supplied and which of its required
    // members it left out: `AutomatedReasoningPolicyIterativeRefinementContent$documents` and
    // `AutomatedReasoningPolicyBuildWorkflowRepairContent$annotations` are both `@required`
    // (`smithy_query(query="closure",operation="StartAutomatedReasoningPolicyBuildWorkflow")`),
    // so each is an absence reported at its own path.
    let rows: [(&str, &str, Value, &str); 2] = [
        (
            "an iterative refinement with no documents",
            "ITERATIVELY_REFINE_POLICY",
            json!({
                "workflowContent": {
                    "iterativeRefinementContent": { "feedback": "tighten the rules" },
                },
            }),
            "sourceContent.workflowContent.iterativeRefinementContent.documents",
        ),
        (
            "a repair with no annotations",
            "REFINE_POLICY",
            json!({ "workflowContent": { "policyRepairAssets": {} } }),
            "sourceContent.workflowContent.policyRepairAssets.annotations",
        ),
    ];

    for (index, (case, workflow_type, source, member_path)) in rows.iter().enumerate() {
        let policy_arn = policy(
            &emu,
            &format!("absent member policy {index}"),
            Some(definition_with_logic(DEFINITION_FORMAT_VERSION)),
        )
        .await;
        let refused = start(&emu, &policy_arn, workflow_type, source.clone()).await;
        assert_eq!(
            (refused.status, refused.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.text("message"),
            absent_member_envelope(member_path),
            "case {case:?}: the envelope must name every member on the way to the absent one, \
             got {:?}",
            refused.body
        );
        assert_eq!(
            held_workflows(&emu, case, &policy_arn).await,
            0,
            "case {case:?}: a refused start must leave the policy holding no workflow"
        );
    }
}
