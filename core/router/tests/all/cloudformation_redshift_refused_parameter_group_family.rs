// SPDX-License-Identifier: CC0-1.0

//! What the `CREATE_FAILED` event of an `AWS::Redshift::ClusterParameterGroup` Amazon Redshift
//! refused reports, end to end over the awsQuery wire.
//!
//! The rule under test: **a resource provider reports a refused downstream call as the
//! exception its SDK raised — the owning service's OWN sentence, whose variable parts come
//! from the request, followed unaltered by that SDK's diagnostic of the call, naming the
//! service as its SDK names it, the HTTP status that service answered, the id of the refused
//! call and how many attempts the SDK made at it — and CloudFormation closes that quote with
//! the token of the resource request and the `HandlerErrorCode` class the failure falls in,
//! which for an exception this type's provider maps NONE of is the class for a service that
//! failed.**
//!
//! Two crates have to agree for that to hold — CloudFormation makes the call and records the
//! event, Amazon Redshift words the refusal — so the suite lives here: a crate-local test
//! target can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: HOW the declared `ParameterGroupFamily`
//! misses the families that service publishes (an engine version no release offers, another
//! engine's family, a published family in the wrong case, a token naming no engine at all) and
//! the template spelling (JSON, and YAML with the short-form tags). The configuration one
//! recording happens to carry is one row of that table. The control is the same declaration
//! over a family that service DOES publish: nothing refuses it, so the resource records no
//! failure at all and the group is really there.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_redshift_parameter_group_declared_name::{
    build_router, create_and_settle, failure_reasons, redshift,
};
use crate::query_wire::{block_of, opt_element, outputs_of};

/// The resource type the rows declare, and the properties each declaration states.
const GROUP_TYPE: &str = "AWS::Redshift::ClusterParameterGroup";
const NAME_PROPERTY: &str = "ParameterGroupName";
const FAMILY_PROPERTY: &str = "ParameterGroupFamily";

/// The logical id every row declares its group under.
const LOGICAL_ID: &str = "Settings";

/// A family Amazon Redshift really publishes, which the control row declares
/// (`CreateClusterParameterGroup$ParameterGroupFamily`: "a valid family name is
/// \"redshift-1.0\"").
const PUBLISHED_FAMILY: &str = "redshift-1.0";

/// The class CloudFormation files a failure its provider mapped NONE of under: the owning
/// SERVICE refused the call, which is a value of the model's own `HandlerErrorCode` enum
/// (`smithy_query(query="shape", shape="HandlerErrorCode")`).
const SERVICE_FAILED: &str = "GeneralServiceException";

/// The status Amazon Redshift answers a parameter value it cannot honour with, which its SDK's
/// diagnostic of the refused call states.
const REFUSED_STATUS: u16 = 400;

/// The name of the service as its own SDK reports it in that diagnostic: Amazon Redshift's
/// `sdkId` (`Redshift`).
const REDSHIFT_SERVICE: &str = "Redshift";

/// The `awsQueryError` code Amazon Redshift answers for a cluster parameter group it does not
/// hold, which is how each row checks the refused create stored nothing.
const GROUP_NOT_FOUND: &str = "ClusterParameterGroupNotFound";

/// The stack statuses a create settles in.
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The sentence Amazon Redshift words a `ParameterGroupFamily` outside its catalogue with:
/// fixed text around the family taken verbatim from the request
/// (`smithy_query(query="doc", shape="CreateClusterParameterGroupMessage",
/// member="ParameterGroupFamily")` — "The parameter group family names associated with the
/// default parameter groups provide you the valid values" — and that operation models no error
/// for a value outside them, so the refusal is this sentence alone).
fn refusal_sentence(family: &str) -> String {
    format!("ParameterGroupFamily {family} is not a valid parameter group family")
}

/// The provider's quoted message and the `HandlerErrorCode` class of one `ResourceStatusReason`
/// written in CloudFormation's handler envelope: `Resource handler returned message: "<the
/// provider's message>" (RequestToken: <token>, HandlerErrorCode: <class>)`.
fn quoted_and_class(case: &str, reason: &str) -> (String, String) {
    const OPENER: &str = "Resource handler returned message: \"";
    const TOKEN: &str = "\" (RequestToken: ";
    const CLASS: &str = ", HandlerErrorCode: ";
    let body = reason
        .strip_prefix(OPENER)
        .unwrap_or_else(|| panic!("case {case:?}: expected the handler envelope, got {reason:?}"));
    let (message, tail) = body
        .split_once(TOKEN)
        .unwrap_or_else(|| panic!("case {case:?}: expected a request token, got {reason:?}"));
    let class = tail
        .split_once(CLASS)
        .and_then(|(_, class)| class.strip_suffix(')'))
        .unwrap_or_else(|| panic!("case {case:?}: expected a HandlerErrorCode, got {reason:?}"));
    (message.to_string(), class.to_string())
}

/// The one reason of this stack's events that a resource PROVIDER answered, which is the one
/// written in the handler envelope.
async fn handler_reason(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let reasons = failure_reasons(router, stack_name).await;
    reasons
        .iter()
        .find(|reason| reason.starts_with("Resource handler returned message:"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a handler failure reason, got {reasons:?}")
        })
        .clone()
}

/// Whether Amazon Redshift holds a cluster parameter group under `name`: the HTTP status and
/// the `awsQueryError` code of that service's own read.
async fn group_in_redshift(router: &MultiServiceRouter, name: &str) -> (u16, Option<String>) {
    let (status, body) = redshift(
        router,
        "DescribeClusterParameterGroups",
        &[(NAME_PROPERTY, name)],
    )
    .await;
    (status, opt_element(&body, "Code"))
}

/// One row: the stack it deploys, the group it declares and the family that declaration states.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    group: &'static str,
    /// The `ParameterGroupFamily` the declaration states, which Amazon Redshift publishes no
    /// engine version for.
    family: &'static str,
    /// Whether the template is written in YAML with the short-form tags rather than in JSON.
    yaml: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an engine version no release offers",
        stack_name: "rs-family-release",
        group: "rs-family-release-group",
        family: "redshift-9.9",
        yaml: false,
    },
    Row {
        case: "another engine's family",
        stack_name: "rs-family-other-engine",
        group: "rs-family-other-engine-group",
        family: "mysql8.0",
        yaml: false,
    },
    Row {
        case: "a published family in the wrong case",
        stack_name: "rs-family-case",
        group: "rs-family-case-group",
        family: "Redshift-1.0",
        yaml: true,
    },
    Row {
        case: "a token naming no engine at all",
        stack_name: "rs-family-token",
        group: "rs-family-token-group",
        family: "notanenginefamily",
        yaml: true,
    },
];

/// The template one row deploys: one parameter group, named so the row can read it back
/// through Amazon Redshift's own API, in the family the row states.
fn template(group: &str, family: &str, yaml: bool) -> String {
    if yaml {
        return format!(
            "\
Resources:
  {LOGICAL_ID}:
    Type: {GROUP_TYPE}
    Properties:
      {NAME_PROPERTY}: {group}
      {FAMILY_PROPERTY}: '{family}'
      Description: a probe group
Outputs:
  GroupRef:
    Value: !Ref {LOGICAL_ID}
"
        );
    }
    json!({
        "Resources": {
            LOGICAL_ID: {
                "Type": GROUP_TYPE,
                "Properties": {
                    NAME_PROPERTY: group,
                    FAMILY_PROPERTY: family,
                    "Description": "a probe group",
                }
            }
        },
        "Outputs": {"GroupRef": {"Value": {"Ref": LOGICAL_ID}}}
    })
    .to_string()
}

#[tokio::test]
async fn a_refused_family_reports_the_services_sentence_its_sdks_diagnostic_and_that_class() {
    for row in ROWS {
        let case = row.case;
        let router = build_router();
        let body = create_and_settle(
            &router,
            case,
            row.stack_name,
            &template(row.group, row.family, row.yaml),
        )
        .await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some(ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused create to roll the stack back rather than \
             publish a group Amazon Redshift never held, got {body}"
        );
        assert!(
            outputs_of(&body).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {body}"
        );

        let reason = handler_reason(&router, case, row.stack_name).await;
        let (quoted, class) = quoted_and_class(case, &reason);

        // The quoted message OPENS with the owning service's own sentence, carrying the family
        // the declaration stated verbatim...
        let sentence = refusal_sentence(row.family);
        assert!(
            quoted.starts_with(&sentence),
            "case {case:?}: expected the quoted message to open with {sentence:?}, got {quoted:?}"
        );
        // ...and nothing of that service's catalogue is stated after it, which belongs to the
        // read that publishes it.
        assert!(
            !quoted.contains("Valid Values"),
            "case {case:?}: expected no catalogue in the quoted message, got {quoted:?}"
        );
        // ...and the diagnostic the SDK of that service appends follows it, nothing of it
        // dropped: the attempt-counting shape, naming the service and the status it answered,
        // with this call's own id and the attempt count after the envelope.
        let opening =
            format!("{sentence} (Service: {REDSHIFT_SERVICE}, Status Code: {REFUSED_STATUS}, Request ID: ");
        let diagnostic = quoted.strip_prefix(opening.as_str()).unwrap_or_else(|| {
            panic!("case {case:?}: expected the diagnostic {opening:?}, got {quoted:?}")
        });
        let (request_id, attempts) = diagnostic
            .split_once(") (SDK Attempt Count: ")
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected an SDK attempt count, got {quoted:?}")
            });
        assert!(
            !request_id.is_empty() && !request_id.contains(' '),
            "case {case:?}: expected the diagnostic to carry this call's own id, got {quoted:?}"
        );
        let counted = attempts.strip_suffix(')').unwrap_or_default();
        assert!(
            counted.parse::<u32>().is_ok_and(|count| count >= 1),
            "case {case:?}: expected a counted number of attempts, got {quoted:?}"
        );

        // And CloudFormation files it under the class for a service that FAILED: this type's
        // provider maps none of that service's parameter-value refusals, so what travels is the
        // service's exception rather than a fault the provider found in the request.
        assert_eq!(
            class, SERVICE_FAILED,
            "case {case:?}: expected the {SERVICE_FAILED} class, got {class:?} in {reason:?}"
        );

        // The refusal was real: Amazon Redshift holds no group under the declared name.
        let (status, code) = group_in_redshift(&router, row.group).await;
        assert_eq!(
            (status, code.as_deref()),
            (404, Some(GROUP_NOT_FOUND)),
            "case {case:?}: expected Amazon Redshift to hold no group named {:?}, got {status} \
             with code {code:?}",
            row.group
        );
    }
}

/// The control: the same declaration over a family Amazon Redshift DOES publish. Nothing
/// refuses it, so the stack completes, no resource records a handler failure, and the group is
/// really there in that family.
#[tokio::test]
async fn a_published_family_reports_no_refusal_and_leaves_the_group_behind() {
    let case = "a group declared in a published family";
    let stack_name = "rs-family-published";
    let group = "rs-family-published-group";
    let router = build_router();

    let body = create_and_settle(
        &router,
        case,
        stack_name,
        &template(group, PUBLISHED_FAMILY, false),
    )
    .await;
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {body} with failure reasons {:?}",
        failure_reasons(&router, stack_name).await
    );
    let reasons = failure_reasons(&router, stack_name).await;
    assert!(
        !reasons
            .iter()
            .any(|reason| reason.contains("Resource handler returned message:")),
        "case {case:?}: expected no handler failure for a published family, got {reasons:?}"
    );

    let (status, read_back) = redshift(
        &router,
        "DescribeClusterParameterGroups",
        &[(NAME_PROPERTY, group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon Redshift to hold the group, got {status} with body \
         {read_back}"
    );
    let reported = block_of(&read_back, "ClusterParameterGroup")
        .unwrap_or_else(|| panic!("case {case:?}: no ClusterParameterGroup in {read_back}"));
    assert_eq!(
        (
            opt_element(reported, NAME_PROPERTY).as_deref(),
            opt_element(reported, FAMILY_PROPERTY).as_deref()
        ),
        (Some(group), Some(PUBLISHED_FAMILY)),
        "case {case:?}: expected the declared name and family on the stored group, got {reported}"
    );
}
