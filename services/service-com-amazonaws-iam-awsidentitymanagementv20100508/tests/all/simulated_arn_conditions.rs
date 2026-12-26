// SPDX-License-Identifier: CC0-1.0

//! A `Condition` clause over an ARN, as `SimulateCustomPolicy` decides it.
//!
//! The rule under test: an ARN condition operator compares the two ARNs COMPONENT BY
//! COMPONENT — "each of the six colon-delimited components of the ARN is checked separately
//! and each can include a multi-character match wildcard (*) or a single-character match
//! wildcard (?)" — so a wildcard written inside one component is spent inside that component
//! and never matches across a `:` into the next, and a clause whose wildcard sits in one
//! component does not match an ARN differing in another. The last component a clause states
//! covers the rest of the ARN, the resource being the component that carries colons of its
//! own. `ArnEquals` and `ArnLike` perform the same comparison and the `ArnNot…` spellings
//! hold exactly where their siblings do not.
//!
//! What follows for a simulation: a statement whose ARN clause does not hold does not apply,
//! so the pair is reported `implicitDeny` — "the policies do not allow the operation" — and
//! `MatchedStatements`, "a list of the statements in the input policies that determine the
//! result" (`EvaluationResult$MatchedStatements`), carries nothing for it.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: which
//! component carries the wildcard, which component the two ARNs differ in, which wildcard is
//! written, how many components each side is written in, whether the resource carries colons
//! of its own, and the operator's spelling and polarity. No single request is the
//! specification.
//!
//! The awsQuery harness, the decision values, the `(action, decision)` reader and the
//! attribution reader are the ones the other simulation suites in this crate share.

use smithy_server_runtime::MultiServiceRouter;

use crate::policy_simulation::{reported, ALLOWED, IMPLICIT_DENY};
use crate::simulated_resource_policy::{attribution, IDENTITY_POLICY};
use crate::user_lifecycle::{call, router};

/// The action every row asks about: one literal action, so the decision a row reports is
/// the clause's and nothing else's.
const ACTION: &str = "sqs:SendMessage";

/// The condition key every row's clause is written over: "the full name of a condition
/// context key, including the service prefix" (`ContextEntry$ContextKeyName`), here the
/// global key a cross-service request carries the calling resource's ARN in.
const SOURCE_ARN: &str = "aws:SourceArn";

/// How a `MatchedStatements` entry identifies the single document these rows supply: the
/// member it arrived in and its position in that member, counted from one.
const FIRST_SUPPLIED_DOCUMENT: &str = "PolicyInputList.1";

/// One `SimulateCustomPolicy` call: the document the request supplies and the one ARN it
/// carries for [`SOURCE_ARN`]. An ARN is supplied as a `string` value — the key types the
/// model declares (`ContextKeyTypeEnum`) name no ARN type of their own.
async fn simulate(router: &MultiServiceRouter, document: &str, source_arn: &str) -> (u16, String) {
    let owned: Vec<(String, String)> = vec![
        ("PolicyInputList.member.1".to_string(), document.to_string()),
        ("ActionNames.member.1".to_string(), ACTION.to_string()),
        (
            "ContextEntries.member.1.ContextKeyName".to_string(),
            SOURCE_ARN.to_string(),
        ),
        (
            "ContextEntries.member.1.ContextKeyValues.member.1".to_string(),
            source_arn.to_string(),
        ),
        (
            "ContextEntries.member.1.ContextKeyType".to_string(),
            "string".to_string(),
        ),
    ];
    let params: Vec<(&str, &str)> = owned
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    call(router, "SimulateCustomPolicy", &params).await
}

/// A policy whose only statement grants [`ACTION`] on every resource, guarded by one
/// `Condition` clause: `operator` over [`SOURCE_ARN`], stating `stated`.
fn guarded_grant(operator: &str, stated: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{ACTION}","Resource":"*","Condition":{{"{operator}":{{"{SOURCE_ARN}":"{stated}"}}}}}}]}}"#
    )
}

/// One row: the clause the grant is guarded by, the ARN the request supplies for its key,
/// and the decision the simulation must report.
struct ArnCase {
    case: &'static str,
    /// The condition operator the clause is written with.
    operator: &'static str,
    /// The ARN the clause states, wildcards included.
    stated: &'static str,
    /// The ARN the request supplies for [`SOURCE_ARN`].
    supplied: &'static str,
    /// The decision reported for [`ACTION`].
    decision: &'static str,
}

/// Rows spanning the placements a wildcard takes in an ARN and the component the two ARNs
/// differ in.
const ARN_CASES: &[ArnCase] = &[
    ArnCase {
        case: "an account-component wildcard, over the same ARN in another account",
        operator: "ArnLike",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: ALLOWED,
    },
    ArnCase {
        case: "an account-component wildcard, over an ARN whose resource carries a colon",
        operator: "ArnLike",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:team:orders",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "an account-component wildcard, over an ARN differing in the resource",
        operator: "ArnLike",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:shipments",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "a region-component wildcard, over an ARN differing in the service",
        operator: "ArnLike",
        stated: "arn:aws:sns:*:000000000000:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "a region-component wildcard, over the same ARN in another region",
        operator: "ArnLike",
        stated: "arn:aws:sqs:*:000000000000:orders",
        supplied: "arn:aws:sqs:eu-west-2:000000000000:orders",
        decision: ALLOWED,
    },
    ArnCase {
        case: "a region-component wildcard in a clause stating no resource component",
        operator: "ArnLike",
        stated: "arn:aws:sqs:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "a partition-component wildcard, over an ARN differing in the region",
        operator: "ArnLike",
        stated: "arn:*:sqs:eu-west-2:000000000000:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "a service-component wildcard, over an ARN differing in the account",
        operator: "ArnLike",
        stated: "arn:aws:*:us-east-1:111111111111:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "a single-character wildcard inside the region component",
        operator: "ArnLike",
        stated: "arn:aws:sqs:us-east-?:000000000000:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: ALLOWED,
    },
    ArnCase {
        case: "a single-character wildcard written where a separator sits",
        operator: "ArnLike",
        stated: "arn:aws:sqs:us-east-1:00000000000?orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "a resource-component wildcard, over a resource carrying colons of its own",
        operator: "ArnLike",
        stated: "arn:aws:logs:us-east-1:000000000000:log-group:app*",
        supplied: "arn:aws:logs:us-east-1:000000000000:log-group:app:log-stream:one",
        decision: ALLOWED,
    },
    ArnCase {
        case: "an exact resource, over a resource carrying further colons",
        operator: "ArnLike",
        stated: "arn:aws:logs:us-east-1:000000000000:log-group:app",
        supplied: "arn:aws:logs:us-east-1:000000000000:log-group:app:log-stream:one",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "the last component stated as a wildcard, covering the rest of the ARN",
        operator: "ArnLike",
        stated: "arn:aws:sqs:*",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: ALLOWED,
    },
    ArnCase {
        case: "an ARN written in fewer components than the clause states",
        operator: "ArnLike",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "the equality spelling, which compares the same way, over a differing resource",
        operator: "ArnEquals",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:team:orders",
        decision: IMPLICIT_DENY,
    },
    ArnCase {
        case: "the equality spelling over the ARN its components do match",
        operator: "ArnEquals",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: ALLOWED,
    },
    ArnCase {
        case: "the negated spelling, over an ARN the clause's components do not match",
        operator: "ArnNotLike",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:team:orders",
        decision: ALLOWED,
    },
    ArnCase {
        case: "the negated spelling, over the ARN the clause's components do match",
        operator: "ArnNotEquals",
        stated: "arn:aws:sqs:us-east-1:*:orders",
        supplied: "arn:aws:sqs:us-east-1:000000000000:orders",
        decision: IMPLICIT_DENY,
    },
];

/// RULE: an ARN condition is decided component by component, so a wildcard written in one of
/// the ARN's colon-delimited components does not match an ARN differing in another — the
/// guarded grant fires only where every component of the stated ARN matches the component in
/// the same position, and a pair no statement applies to is reported `implicitDeny` with
/// nothing under `MatchedStatements`.
#[tokio::test]
async fn an_arn_clause_is_decided_component_by_component() {
    let router = router();

    for case in ARN_CASES {
        let document = guarded_grant(case.operator, case.stated);
        let (status, body) = simulate(&router, &document, case.supplied).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200, got {status}: {body}",
            case.case
        );
        assert_eq!(
            reported(&body),
            vec![(ACTION.to_string(), case.decision.to_string())],
            "case {:?}: expected {:?}, got {body}",
            case.case,
            case.decision
        );
        // Only a statement that APPLIED determines the result, so a clause that does not
        // hold leaves the matched statements empty.
        let attributed = attribution(&body);
        let expected = if case.decision == ALLOWED {
            vec![(
                FIRST_SUPPLIED_DOCUMENT.to_string(),
                IDENTITY_POLICY.to_string(),
            )]
        } else {
            Vec::new()
        };
        assert_eq!(
            attributed, expected,
            "case {:?}: expected the matched statements {expected:?}, got {attributed:?}: \
             {body}",
            case.case
        );
    }
}
