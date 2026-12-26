// SPDX-License-Identifier: CC0-1.0

//! An ARN a request carries is resolved in the NAMESPACE and the REGION the call acts in,
//! end to end over the wire.
//!
//! RULE: a WAFv2 resource lives in the namespace and the Region its own ARN names
//! (`arn:<partition>:wafv2:<region>:<account>:<global|regional>/<kind>/<name>/<id>`), and a
//! regional web ACL protects only resources served in its own Region and partition. So an ARN
//! that names another namespace, Region or partition than the call acts in is a reference the
//! request cannot use AT ALL — which is `WAFInvalidParameterException` with `Field`
//! `RESOURCE_ARN`, the rejected ARN in `Parameter`, and WAF's one ARN sentence ("your request
//! references an ARN that is malformed, or corresponds to a resource with which [it] can't be
//! [used]", `WAFInvalidParameterException`'s own doc). It is NOT a refusal naming some other
//! member, and it is NOT the retry-me `WAFUnavailableEntityException`, which WAF reserves for
//! a resource that exists and is not yet resolvable: no retry makes an ARN of another Region
//! resolvable here.
//!
//! Each rule is asserted over a TABLE spanning what it generalises over: both namespaces in
//! both directions for `GetEvent`'s own web ACL reference, and every protected resource kind
//! a regional web ACL can be put in front of, each named in its own Region and in another, for
//! `AssociateWebACL`.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::parameter_validation::error_message;
use crate::web_acl_associations::PROTECTED_RESOURCES;
use crate::web_acl_lifecycle::{create_web_acl, Waf, TEST_REGION};

/// The error type every refusal below answers.
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// The `ParameterExceptionField` value naming a resource ARN
/// (`smithy_query(query="shape",shape="ParameterExceptionField")` lists `RESOURCE_ARN`),
/// spelled out here rather than imported so this suite pins the value.
const FIELD_RESOURCE_ARN: &str = "RESOURCE_ARN";

/// WAF's one sentence for an ARN it will not accept, as recorded.
const ARN_NOT_VALID: &str = "The ARN isn't valid. A valid ARN begins with arn: and includes \
     other information separated by colons or slashes.";

/// An `EntityId`-shaped id no event carries, for a `GetEvent` whose refusal must be about
/// the ARN rather than about the event.
const EVENT_ID: &str = "00000000-1111-2222-3333-444444444444";

/// The refusal must report the ARN under `RESOURCE_ARN`, with WAF's one ARN sentence.
fn assert_names_the_arn(body: &Value, arn: &str, case: &str) {
    assert_eq!(
        (
            body["__type"].as_str().unwrap_or_default(),
            body["Field"].as_str(),
            body["Parameter"].as_str(),
            body["Reason"].as_str(),
        ),
        (
            INVALID_PARAMETER,
            Some(FIELD_RESOURCE_ARN),
            Some(arn),
            Some(ARN_NOT_VALID),
        ),
        "case {case:?}: the refusal must name the ARN under {FIELD_RESOURCE_ARN}, got {body}"
    );
    assert_eq!(
        error_message(body),
        format!("Error reason: {ARN_NOT_VALID}, field: {FIELD_RESOURCE_ARN}, parameter: {arn}"),
        "case {case:?}: the message must be composed from Reason, Field and Parameter, got \
         {body}"
    );
}

/// RULE: `GetEvent` resolves `WebAclArn` UNDER the `Scope` the request names, so an ARN of
/// the other namespace is refused as the ARN it is — naming `RESOURCE_ARN` and the ARN, not
/// the scope, which is a value the enum declares.
///
/// Both directions are rows: a regional ARN under the global scope, and a global ARN under
/// the regional one.
#[tokio::test]
async fn get_event_refuses_a_web_acl_arn_of_another_namespace_as_the_arn() {
    for (case, holding_scope, asked_scope) in [
        (
            "a regional web ACL asked for under the global scope",
            "REGIONAL",
            "CLOUDFRONT",
        ),
        (
            "a global web ACL asked for under the regional scope",
            "CLOUDFRONT",
            "REGIONAL",
        ),
    ] {
        let waf = Waf::new();
        let (_id, arn, _lock) =
            create_web_acl(&waf, holding_scope, "event-acl", json!([])).await;
        let (status, answered) = waf
            .call(
                "GetEvent",
                json!({ "Scope": asked_scope, "EventId": EVENT_ID, "WebAclArn": &arn }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an ARN of another namespace must be refused, got status {status} \
             and body {answered}"
        );
        assert_names_the_arn(&answered, &arn, case);
    }
}

/// The other side of the rule: an ARN of the namespace the request DOES name gets past the
/// reference judgement, so what the rows above are refused for is the namespace and not the
/// call — a web ACL that holds no such event answers the not-found refusal instead, and a
/// malformed ARN answers the same ARN refusal.
#[tokio::test]
async fn get_event_resolves_a_web_acl_arn_of_the_namespace_it_names() {
    let waf = Waf::new();
    for scope in ["REGIONAL", "CLOUDFRONT"] {
        let (_id, arn, _lock) =
            create_web_acl(&waf, scope, &format!("event-acl-{scope}"), json!([])).await;
        let case = format!("a {scope} web ACL asked for under its own scope");
        let answered = waf
            .refused(
                "GetEvent",
                json!({ "Scope": scope, "EventId": EVENT_ID, "WebAclArn": &arn }),
                "WAFNonexistentItemException",
                &case,
            )
            .await;
        assert_eq!(
            error_message(&answered),
            "AWS WAF couldn’t perform the operation because your resource doesn’t exist.",
            "case {case:?}: an ARN of this namespace resolves, so the event is what is \
             missing, got {answered}"
        );

        // A value that is no wafv2 ARN at all is the SAME refusal the other-namespace rows
        // earn: WAF answers both ways a reference fails alike.
        let malformed = format!("arn:aws:wafv2:{TEST_REGION}:000000000000:webacl");
        let (status, answered) = waf
            .call(
                "GetEvent",
                json!({ "Scope": scope, "EventId": EVENT_ID, "WebAclArn": &malformed }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a malformed ARN must be refused, got status {status} and body \
             {answered}"
        );
        assert_names_the_arn(&answered, &malformed, &format!("{case}, malformed"));
    }
}

/// RULE, on the order of the two judgements: the `Scope` VALUE is judged before the ARN is
/// resolved within it, so a token the `Scope` enum does not declare is answered as the scope
/// it is not — never as the ARN, which carries no namespace such a token could name.
///
/// The rows are the ways a token can miss the vocabulary: the name of the global namespace
/// itself (which every CLOUDFRONT-scoped resource's ARN carries as its leading segment), a
/// declared value in the wrong case, and a word no scope uses.
#[tokio::test]
async fn get_event_judges_an_undeclared_scope_before_the_arn() {
    let waf = Waf::new();
    let (_id, arn, _lock) = create_web_acl(&waf, "REGIONAL", "event-scope-acl", json!([])).await;
    for scope in ["GLOBAL", "regional", "NOT_A_SCOPE"] {
        let case = format!("GetEvent naming the scope {scope:?}");
        let (status, answered) = waf
            .call_from(
                TEST_REGION,
                "GetEvent",
                json!({ "Scope": scope, "EventId": EVENT_ID, "WebAclArn": &arn }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a token outside the Scope vocabulary must be refused, got status \
             {status} and body {answered}"
        );
        // Whichever refusal WAF words it with — its own bad-parameter one for a scope token
        // it reads, the request validator's value-set clause for one it does not — the
        // answer is about the SCOPE, so it never reports the ARN.
        assert_ne!(
            answered["Field"].as_str(),
            Some(FIELD_RESOURCE_ARN),
            "case {case:?}: an undeclared scope must not be answered about the ARN, got \
             {answered}"
        );
        assert!(
            !error_message(&answered).contains(arn.as_str()),
            "case {case:?}: an undeclared scope must not be answered about the ARN, got \
             {answered}"
        );
    }
}

/// The ARN `arn` with its Region segment replaced by `region`: the same resource form in
/// another Region, which is what a regional web ACL can never be put in front of.
fn in_region(arn: &str, region: &str) -> String {
    let mut fields: Vec<&str> = arn.split(':').collect();
    fields[3] = region;
    fields.join(":")
}

/// RULE: `AssociateWebACL` refuses a `ResourceArn` served outside the regional web ACL's own
/// Region as the ARN it is — a parameter error naming `RESOURCE_ARN`, not the retry-me
/// unavailable-entity class — for every protected resource kind the API documents, and
/// accepts the same form in the web ACL's own Region.
#[tokio::test]
async fn associate_web_acl_refuses_a_resource_arn_of_another_region_as_the_arn() {
    // A Region that is not the one the harness signs for, so every row's ARN names a Region
    // the web ACL's namespace does not serve.
    let elsewhere = "eu-central-1";
    for (index, (case, resource_arn, _resource_type)) in PROTECTED_RESOURCES.iter().enumerate() {
        let waf = Waf::new();
        let (_id, web_acl_arn, _lock) = create_web_acl(
            &waf,
            "REGIONAL",
            &format!("region-bound-acl-{index}"),
            json!([]),
        )
        .await;

        // The form in ANOTHER Region: refused, naming the ARN.
        let foreign = in_region(resource_arn, elsewhere);
        let foreign_case = format!("{case} in {elsewhere}");
        let (status, answered) = waf
            .call(
                "AssociateWebACL",
                json!({ "ResourceArn": &foreign, "WebACLArn": &web_acl_arn }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {foreign_case:?}: a resource of another Region must be refused, got status \
             {status} and body {answered}"
        );
        assert_names_the_arn(&answered, &foreign, &foreign_case);
        // Nothing was bound: the refusal left no association behind.
        let listed = waf
            .ok(
                "GetWebACLForResource",
                json!({ "ResourceArn": &foreign }),
            )
            .await;
        assert!(
            listed["WebACL"].is_null(),
            "case {foreign_case:?}: a refused association must bind nothing, got {listed}"
        );

        // The SAME form in the web ACL's own Region is bound, so what the row above is
        // refused for is the Region and not the resource kind. A CloudFront-scoped resource
        // kind is not one a regional web ACL fronts at all, so the scope judgement answers
        // it — those rows are the sibling suite's
        // (`crate::web_acl_scope_for_resource_kind`), and here only the Region is varied.
        let own_case = format!("{case} in {TEST_REGION}");
        let (status, answered) = waf
            .call(
                "AssociateWebACL",
                json!({ "ResourceArn": resource_arn, "WebACLArn": &web_acl_arn }),
            )
            .await;
        if status != 200 {
            // A kind whose own `Scope` is not this web ACL's is refused for that instead,
            // and never with the ARN sentence about the resource.
            assert_ne!(
                answered["Parameter"].as_str(),
                Some(*resource_arn),
                "case {own_case:?}: a resource of the web ACL's own Region must not be \
                 refused as its ARN, got {answered}"
            );
            continue;
        }
        let bound = waf
            .ok("GetWebACLForResource", json!({ "ResourceArn": resource_arn }))
            .await;
        assert_eq!(
            bound["WebACL"]["ARN"].as_str(),
            Some(web_acl_arn.as_str()),
            "case {own_case:?}: the web ACL must be in front of the resource, got {bound}"
        );
    }
}
