// SPDX-License-Identifier: CC0-1.0

//! Which recorded resources a managed rule's SCOPE selects, and the verdict TRANSITION
//! each selected resource publishes onto the default EventBridge bus.
//!
//! The rule under test: a Config rule evaluates exactly the recorded resources its scope
//! selects — every resource of the rule's kind when it names no scope, the resource types
//! it lists, the one resource id it names beside that type, or the resources carrying the
//! tag it names — and publishes one `Config Rules Compliance Change` event per resource
//! whose verdict MOVED, carrying the verdict that now holds and, when it replaced one, the
//! verdict it replaced. A resource the scope does not select is placed by the rule at no
//! verdict and publishes nothing.
//!
//! The suite drives the same services the sibling suite mounts
//! ([`crate::config_recorded_resource_compliance::Emulator`]) and reuses its harness: the
//! recorder reads the buckets it records from Amazon S3's own API, Config publishes the
//! compliance change to EventBridge, and the bus delivers it to the SQS queue a rule
//! targets.

use serde_json::{json, Value};

use crate::config_recorded_resource_compliance::{
    assert_envelope, reported, Emulator, BUCKET_RESOURCE_TYPE, COMPLIANT, ENABLED, NON_COMPLIANT,
    VERSIONING_RULE,
};

/// The bucket whose versioning each row changes: the one every narrowing row's scope
/// selects, and the one that carries [`SCOPE_TAG`].
const IN_SCOPE_BUCKET: &str = "in-scope-bucket";

/// A second recorded bucket, created the same way but carrying no tag: the control a
/// narrowing row's scope must leave out and a widening row's scope must take in.
const OTHER_BUCKET: &str = "other-bucket";

/// The tag [`IN_SCOPE_BUCKET`] carries, which the tag-scoped rows select by.
const SCOPE_TAG: (&str, &str) = ("stage", "prod");

/// The name every row writes its rule under.
const RULE: &str = "scoped-versioning-rule";

/// The queue every row's EventBridge rule targets.
const QUEUE: &str = "compliance-events";

/// One row of the scope table: the `Scope` the rule is written with (`None` for a rule
/// that names none) and the buckets that scope selects, which are exactly the buckets the
/// rule must place at a verdict.
struct ScopeCase {
    case: &'static str,
    scope: Option<Value>,
    covered: &'static [&'static str],
}

/// The buckets `covered` names, sorted, as the ids reported by the events and by the read
/// path are compared against.
fn sorted(covered: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = covered.iter().map(|name| (*name).to_string()).collect();
    names.sort();
    names
}

/// A rule narrowed along the RESOURCE dimension: by nothing, and by one resource id beside
/// its type — the form the recorded check writes. (The type on its own is the scope the
/// sibling suite's own transition table already covers, so it is not repeated here.)
#[tokio::test]
async fn a_rules_resource_scope_selects_whose_verdict_transitions_are_published() {
    let cases: [ScopeCase; 2] = [
        ScopeCase {
            case: "no scope at all",
            scope: None,
            covered: &[IN_SCOPE_BUCKET, OTHER_BUCKET],
        },
        ScopeCase {
            case: "the resource type and the one resource id",
            scope: Some(json!({
                "ComplianceResourceTypes": [BUCKET_RESOURCE_TYPE],
                "ComplianceResourceId": IN_SCOPE_BUCKET,
            })),
            covered: &[IN_SCOPE_BUCKET],
        },
    ];
    for row in cases {
        verdict_transitions_of(row).await;
    }
}

/// The same rule narrowed along the TAG dimension: a tag key alone, which selects whatever
/// value the resource holds for that key. (A key beside a value is the scope the sibling
/// suite's own table already covers.)
#[tokio::test]
async fn a_rules_tag_scope_selects_whose_verdict_transitions_are_published() {
    let cases: [ScopeCase; 1] = [ScopeCase {
        case: "a tag key alone",
        scope: Some(json!({ "TagKey": SCOPE_TAG.0 })),
        covered: &[IN_SCOPE_BUCKET],
    }];
    for row in cases {
        verdict_transitions_of(row).await;
    }
}

/// Drive ONE row: write the rule with that row's scope over two recorded buckets, and
/// assert the first verdict of every bucket the scope selects and the transition the one
/// configuration change moves.
async fn verdict_transitions_of(row: ScopeCase) {
    let ScopeCase {
        case,
        scope,
        covered,
    } = row;
    let emulator = Emulator::new();
    let queue_url = emulator.queue_fed_by_compliance_changes(QUEUE).await;
    emulator.recording().await;
    emulator.create_bucket(IN_SCOPE_BUCKET, &[SCOPE_TAG]).await;
    emulator.create_bucket(OTHER_BUCKET, &[]).await;

    let mut rule = json!({
        "ConfigRuleName": RULE,
        "Source": { "Owner": "AWS", "SourceIdentifier": VERSIONING_RULE },
    });
    if let Some(scope) = &scope {
        rule["Scope"] = scope.clone();
    }
    emulator
        .config("PutConfigRule", &json!({ "ConfigRule": rule }))
        .await;

    // The first verdict of every selected bucket, which no call delivered: both buckets
    // were created with versioning off, so each selected one is placed NON_COMPLIANT,
    // replacing no verdict.
    let first = emulator.drain_at_least(&queue_url, covered.len()).await;
    assert_eq!(
        first.len(),
        covered.len(),
        "case {case:?}: expected one first verdict per selected bucket {covered:?}, got \
         {first:?}"
    );
    let mut placed: Vec<String> = Vec::new();
    for (position, event) in first.iter().enumerate() {
        assert_envelope(case, position, event, RULE);
        let (new_verdict, old_verdict, resource) = reported(event);
        assert_eq!(
            (new_verdict, old_verdict),
            (Some(NON_COMPLIANT), None),
            "case {case:?}: event {position} must report the first verdict of a bucket \
             with versioning off and replace none, got {event}"
        );
        placed.push(resource.unwrap_or_default().to_string());
    }
    placed.sort();
    assert_eq!(
        placed,
        sorted(covered),
        "case {case:?}: exactly the buckets the scope selects must be placed, got {first:?}"
    );

    // Enabling versioning on the selected bucket MOVES its verdict, which publishes a
    // second event carrying the verdict that now holds and the one it replaced. The other
    // bucket's configuration did not change, so its verdict did not move and it publishes
    // nothing.
    emulator.set_versioning(IN_SCOPE_BUCKET, ENABLED).await;
    let second = emulator.drain_at_least(&queue_url, 1).await;
    assert_eq!(
        second.len(),
        1,
        "case {case:?}: enabling versioning must move exactly one verdict, got {second:?}"
    );
    assert_envelope(case, 0, &second[0], RULE);
    assert_eq!(
        reported(&second[0]),
        (Some(COMPLIANT), Some(NON_COMPLIANT), Some(IN_SCOPE_BUCKET)),
        "case {case:?}: the second event must report the verdict that now holds, the one \
         it replaced and the bucket it is about, got {}",
        second[0]
    );

    // Nothing further is owed: the passes that keep running re-evaluate the same buckets
    // and find no verdict moved.
    let quiet = emulator.drain_while_quiet(&queue_url).await;
    assert!(
        quiet.is_empty(),
        "case {case:?}: a re-evaluation that moves no verdict must publish nothing, got \
         {quiet:?}"
    );

    // And the verdicts the events reported are the ones the rule's own read path holds:
    // one result per selected bucket, the changed one at the verdict it moved to.
    let mut verdicts = emulator.recorded_verdicts(RULE).await;
    verdicts.sort();
    let mut wanted: Vec<(String, String, String)> = covered
        .iter()
        .map(|bucket| {
            let verdict = if *bucket == IN_SCOPE_BUCKET {
                COMPLIANT
            } else {
                NON_COMPLIANT
            };
            (
                BUCKET_RESOURCE_TYPE.to_string(),
                (*bucket).to_string(),
                verdict.to_string(),
            )
        })
        .collect();
    wanted.sort();
    assert_eq!(
        verdicts, wanted,
        "case {case:?}: the rule must hold exactly the results its scope selects"
    );
}
