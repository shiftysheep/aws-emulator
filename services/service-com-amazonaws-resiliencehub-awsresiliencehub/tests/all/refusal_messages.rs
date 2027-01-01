// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a refusal, end to end over HTTP.
//!
//! The `message` of an error is part of the contract a client reads — it branches on
//! the text to tell one 404 or 409 from another — so each suite below asserts the
//! whole sentence, not just the status and the error code.
//!
//! Four rules are under test, each over a TABLE that spans its class rather than the
//! one request that exposed it:
//!
//! 1. a value one of the rules this service's request schema declares refused is reported
//!    as that validator's own bracketed findings — the expression, the bound, the count or
//!    the value set the rule declares, beside what the request carried — whichever
//!    operation and whichever member carried it; a violation that validator states no
//!    finding for keeps the common framework wording;
//! 2. an `appArn` under which nothing is stored is the same sentence from every
//!    operation that resolves one, and likewise a `policyArn`;
//! 3. a `CreateApp`/`UpdateApp` that cannot attach the policy it names states the
//!    attach failure and names the application as well as the policy;
//! 4. a name or a template resource already taken is refused with the conflict
//!    sentence for that kind of duplicate.
//!
//! A fifth rule is about the DOCUMENT those sentences travel in rather than their text: a
//! failure this service answers names its error SHAPE in BOTH places a JSON failure can name
//! it — the `x-amzn-errortype` response header a REST client resolves the class from, and the
//! body's `__type` discriminator beside that error shape's own modelled members — and both
//! carry the same token, the error shape's name.
//!
//! The harness (`emulator`, `post`, `Reply`, `create_a_policy`) is the one
//! `application_lifecycle` drives every request of this crate's suites through: the
//! real wire path, `MultiServiceRouter::dispatch` with a restJson1 request.

use serde_json::{json, Value};

use super::application_lifecycle::{create_a_policy, emulator, get, post, required_objectives, Reply, ACCOUNT, REGION};
use service_com_amazonaws_resiliencehub_awsresiliencehub::service::error_type_locator::SHAPE_DISCRIMINATOR;
use smithy_server_runtime::MultiServiceRouter;

/// The `@pattern` of the `Arn` shape, transcribed from the model
/// (`smithy_query(query="shape",shape="Arn")`). Every `appArn` and `policyArn` member
/// targets it.
const ARN_PATTERN: &str = "^arn:(aws|aws-cn|aws-iso|aws-iso-[a-z]{1}|aws-us-gov):\
                           [A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:([a-z]{2}-((iso[a-z]{0,1}-)|\
                           (gov-)){0,1}[a-z]+-[0-9]):[0-9]{12}:[A-Za-z0-9/]\
                           [A-Za-z0-9:_/+.-]{0,1023}$";

/// The `@pattern` of the `EntityName` shape, transcribed from the model
/// (`smithy_query(query="shape",shape="EntityName")`): `CreateApp$name`,
/// `CreateResiliencyPolicy$policyName`, `StartAppAssessment$assessmentName` and
/// `CreateAppVersionResource$resourceName` all target it.
const ENTITY_NAME_PATTERN: &str = r"^[A-Za-z0-9][A-Za-z0-9_\-]{1,59}$";

/// The `@pattern` of the `EntityVersion` shape, transcribed from the model
/// (`smithy_query(query="operation",operation="DescribeAppVersionTemplate")`, whose
/// `appVersion` targets it).
const ENTITY_VERSION_PATTERN: &str = r"^\S{1,50}$";

/// The `@pattern` of the `CustomerId` shape, transcribed from the model
/// (`smithy_query(query="operation",operation="CreateAppVersionResource")`, whose
/// `awsAccountId` targets it).
const CUSTOMER_ID_PATTERN: &str = "^[0-9]{12}$";

/// The `@pattern` of the `AwsRegion` shape, transcribed from the model
/// (`smithy_query(query="operation",operation="CreateAppVersionResource")`, whose
/// `awsRegion` targets it).
const AWS_REGION_PATTERN: &str = "^[a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-[0-9]$";

/// The `@pattern` of the `NextToken` shape, transcribed from the model
/// (`smithy_query(query="operation",operation="ListAppVersions")`, whose `nextToken`
/// targets it).
const NEXT_TOKEN_PATTERN: &str = r"^\S{1,2000}$";

/// The widest `message` any of this service's errors carries: every one of them
/// targets `String500` (`smithy_query(query="shape",shape="ValidationException")`).
const MAX_MESSAGE_LENGTH: usize = 500;

/// An `appArn` of the right shape that nothing was ever stored under.
fn unknown_app_arn(id: &str) -> String {
    format!("arn:aws:resiliencehub:{REGION}:{ACCOUNT}:app/{id}")
}

/// A `policyArn` of the right shape that nothing was ever stored under.
fn unknown_policy_arn(id: &str) -> String {
    format!("arn:aws:resiliencehub:{REGION}:{ACCOUNT}:resiliency-policy/{id}")
}

/// Create an application named `name` and answer its ARN.
async fn create_an_app(router: &MultiServiceRouter, name: &str) -> String {
    let reply = post(router, "/create-app", &json!({"name": name})).await;
    reply.ok(name)["app"]["appArn"]
        .as_str()
        .expect("a minted appArn")
        .to_string()
}

/// The `message` the refusal carried.
fn message(reply: &Reply) -> String {
    reply.body["message"].as_str().unwrap_or_default().to_string()
}

/// The constraint report this service states for one value outside one member's
/// `@pattern`.
fn pattern_report(pattern: &str, value: &str) -> String {
    format!("[ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"]")
}

/// One row of the constraint-report table: a request carrying one value outside the
/// `@pattern` of the member it was sent for.
struct PatternCase {
    label: &'static str,
    target: &'static str,
    body: Value,
    /// The expression the value had to satisfy.
    pattern: &'static str,
    /// The value that did not satisfy it, as the report echoes it.
    value: String,
}

/// A value outside a member's modelled `@pattern` is refused with this service's own
/// constraint report — the expression and the value, bracketed — whichever operation
/// and whichever member carried it.
#[tokio::test]
async fn a_value_outside_a_modelled_pattern_is_refused_with_the_constraint_report() {
    let router = emulator();
    let app_arn = create_an_app(&router, "pattern-report-app").await;
    // 61 characters: one past `EntityName`'s `[A-Za-z0-9]` head plus 59 tail
    // characters.
    let too_long_name = format!("a{}", "b".repeat(60));

    let cases = vec![
        PatternCase {
            label: "CreateApp name holding spaces",
            target: "/create-app",
            body: json!({"name": "a name with spaces"}),
            pattern: ENTITY_NAME_PATTERN,
            value: "a name with spaces".to_string(),
        },
        PatternCase {
            label: "CreateApp name one character short of the pattern's tail",
            target: "/create-app",
            body: json!({"name": "a"}),
            pattern: ENTITY_NAME_PATTERN,
            value: "a".to_string(),
        },
        PatternCase {
            label: "CreateApp name one character past the pattern's tail",
            target: "/create-app",
            body: json!({"name": too_long_name.clone()}),
            pattern: ENTITY_NAME_PATTERN,
            value: too_long_name.clone(),
        },
        PatternCase {
            label: "CreateApp awsApplicationArn that is not an ARN",
            target: "/create-app",
            body: json!({"name": "another-app", "awsApplicationArn": "arn:aws:bogus"}),
            pattern: ARN_PATTERN,
            value: "arn:aws:bogus".to_string(),
        },
        PatternCase {
            label: "DescribeApp appArn that is not an ARN",
            target: "/describe-app",
            body: json!({"appArn": "not-an-arn"}),
            pattern: ARN_PATTERN,
            value: "not-an-arn".to_string(),
        },
        PatternCase {
            label: "DescribeResiliencyPolicy policyArn that is not an ARN",
            target: "/describe-resiliency-policy",
            body: json!({"policyArn": "not-an-arn"}),
            pattern: ARN_PATTERN,
            value: "not-an-arn".to_string(),
        },
        PatternCase {
            label: "DeleteResiliencyPolicy policyArn that is empty",
            target: "/delete-resiliency-policy",
            body: json!({"policyArn": ""}),
            pattern: ARN_PATTERN,
            value: String::new(),
        },
        PatternCase {
            label: "CreateResiliencyPolicy policyName holding a punctuation character",
            target: "/create-resiliency-policy",
            body: json!({
                "policyName": "policy!name",
                "tier": "Important",
                "policy": required_objectives(3600),
            }),
            pattern: ENTITY_NAME_PATTERN,
            value: "policy!name".to_string(),
        },
        PatternCase {
            label: "DescribeAppVersionTemplate appVersion holding whitespace",
            target: "/describe-app-version-template",
            body: json!({"appArn": app_arn, "appVersion": "draft version"}),
            pattern: ENTITY_VERSION_PATTERN,
            value: "draft version".to_string(),
        },
        PatternCase {
            label: "StartAppAssessment assessmentName holding a punctuation character",
            target: "/start-app-assessment",
            body: json!({
                "appArn": app_arn,
                "appVersion": "release",
                "assessmentName": "assessment$1",
            }),
            pattern: ENTITY_NAME_PATTERN,
            value: "assessment$1".to_string(),
        },
        PatternCase {
            label: "CreateAppVersionResource awsAccountId that is not twelve digits",
            target: "/create-app-version-resource",
            body: json!({
                "appArn": app_arn,
                "logicalResourceId": {"identifier": "Probe"},
                "physicalResourceId": "probe",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["probe-tier"],
                "awsAccountId": "12",
            }),
            pattern: CUSTOMER_ID_PATTERN,
            value: "12".to_string(),
        },
        PatternCase {
            label: "CreateAppVersionResource awsRegion in the wrong case",
            target: "/create-app-version-resource",
            body: json!({
                "appArn": app_arn,
                "logicalResourceId": {"identifier": "Probe"},
                "physicalResourceId": "probe",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["probe-tier"],
                "awsRegion": "US-East-1",
            }),
            pattern: AWS_REGION_PATTERN,
            value: "US-East-1".to_string(),
        },
        PatternCase {
            label: "ListAppVersions nextToken holding whitespace",
            target: "/list-app-versions",
            body: json!({"appArn": app_arn, "nextToken": "page two"}),
            pattern: NEXT_TOKEN_PATTERN,
            value: "page two".to_string(),
        },
    ];

    for case in cases {
        let refused = post(&router, case.target, &case.body).await;
        refused.refused(case.label, 400, "ValidationException");
        let expected = pattern_report(case.pattern, &case.value);
        let actual = message(&refused);
        assert_eq!(
            actual, expected,
            "case {:?}: expected the constraint report {expected:?}, got {actual:?}",
            case.label
        );
        assert!(
            actual.chars().count() <= MAX_MESSAGE_LENGTH,
            "case {:?}: expected a message within the modelled {MAX_MESSAGE_LENGTH} \
             characters, got {} ({actual:?})",
            case.label,
            actual.chars().count()
        );
    }
}

/// A request breaking the `@pattern` of SEVERAL members is reported once, as one
/// bracketed list holding an entry per violated member.
#[tokio::test]
async fn one_report_holds_an_entry_per_member_outside_its_pattern() {
    let router = emulator();
    let refused = post(
        &router,
        "/create-app",
        &json!({"name": "bad name", "policyArn": "not-an-arn"}),
    )
    .await;
    refused.refused("two members outside their patterns", 400, "ValidationException");
    let actual = message(&refused);
    // The order the walk finds the members in is the framework's, so the entries are
    // asserted as a set inside the one report.
    assert!(
        actual.starts_with('[') && actual.ends_with(']'),
        "case {:?}: expected one bracketed report, got {actual:?}",
        "two members outside their patterns"
    );
    for entry in [
        format!("ECMA 262 regex \"{ENTITY_NAME_PATTERN}\" does not match input string \"bad name\""),
        format!("ECMA 262 regex \"{ARN_PATTERN}\" does not match input string \"not-an-arn\""),
    ] {
        assert!(
            actual.contains(&entry),
            "case {:?}: expected the report to hold {entry:?}, got {actual:?}",
            "two members outside their patterns"
        );
    }
}

/// The values the modelled `AppAssessmentScheduleType` admits, in the order the model
/// declares them (`smithy_query(query="shape",shape="AppAssessmentScheduleType")`): the
/// value set a finding about a value outside it lists.
const ASSESSMENT_SCHEDULE_VALUES: [&str; 2] = ["Disabled", "Daily"];

/// A value of exactly `characters` characters, for a row that is about a member's
/// `@length` ceiling rather than about what the value says.
fn value_of(characters: usize) -> String {
    "x".repeat(characters)
}

/// One row of the findings table: a request carrying one value outside one rule its
/// request schema declares, and the WHOLE report that rule's class is stated with.
struct FindingCase {
    label: &'static str,
    target: &'static str,
    body: Value,
    /// The report the refusal must carry, bracketed list and all.
    report: String,
}

/// EVERY modelled-constraint class this service's request schema refuses is reported as
/// that validator's own bracketed findings — the bound, the count, the value set or the
/// expression the rule declares, beside what the request carried — and never in the
/// AWS-wide `N validation error(s) detected: Value '…' at '…' failed to satisfy
/// constraint: …` envelope.
///
/// The rows differ along the CLASS of rule broken (a string under its floor and over its
/// ceiling, an array under and over its element bounds, a number under its floor and over
/// its ceiling, a value outside an enumerated set), along WHERE in the request the value
/// travelled (a top-level member, a list element's member, a map entry's member) and along
/// WHICH operation and member carried it — the report names no member path either way. A
/// MAP is the request's own JSON object, so its own ceiling is a property count: that is the
/// one row whose finding is about the object rather than about a value.
#[tokio::test]
async fn a_value_outside_a_modelled_constraint_is_refused_with_the_validators_findings() {
    let router = emulator();
    let app_arn = create_an_app(&router, "constraint-findings-app").await;
    // One character past `String255`'s ceiling, and one past `Sort$field`'s own.
    let past_string255 = value_of(256);
    // An objective for every failure type a policy has to state, with ONE value put under
    // its modelled floor: the other five stay inside their range, so the report holds the
    // one finding about the value that broke a rule.
    let mut negative_rto = required_objectives(3600);
    negative_rto["Software"]["rtoInSecs"] = json!(-1);
    let entry = |id: usize| json!({"groupingRecommendationId": format!("grouping-{id}")});
    let request_entry = |id: usize| {
        json!({
            "entryId": format!("entry-{id}"),
            "referenceId": format!("reference-{id}"),
            "excluded": true,
        })
    };
    // 51 entries: one past `TagMap`'s modelled maximum of 50.
    let overlarge_tags: Value = (1..=51)
        .map(|entry| (format!("key{entry}"), json!(format!("value{entry}"))))
        .collect::<serde_json::Map<String, Value>>()
        .into();

    let cases = vec![
        FindingCase {
            label: "CreateApp clientToken under its modelled length floor",
            target: "/create-app",
            body: json!({"name": "token-floor-app", "clientToken": ""}),
            report: r#"[string "" is too short (length: 0, required minimum: 1)]"#.to_string(),
        },
        FindingCase {
            label: "DeleteApp clientToken under the same floor on another operation",
            target: "/delete-app",
            body: json!({"appArn": app_arn.clone(), "clientToken": ""}),
            report: r#"[string "" is too short (length: 0, required minimum: 1)]"#.to_string(),
        },
        FindingCase {
            label: "ListMetrics dataSource past its modelled length ceiling",
            target: "/list-metrics",
            body: json!({"dataSource": past_string255.clone()}),
            report: format!(
                "[string \"{past_string255}\" is too long (length: 256, maximum allowed: 255)]"
            ),
        },
        FindingCase {
            label: "ListMetrics sorts entry field past the same ceiling, nested in a list",
            target: "/list-metrics",
            body: json!({"sorts": [{"field": past_string255.clone(), "ascending": true}]}),
            report: format!(
                "[string \"{past_string255}\" is too long (length: 256, maximum allowed: 255)]"
            ),
        },
        FindingCase {
            label: "RejectResourceGroupingRecommendations entries past their element ceiling",
            target: "/reject-resource-grouping-recommendations",
            body: json!({
                "appArn": app_arn.clone(),
                "entries": (1..=31).map(entry).collect::<Vec<Value>>(),
            }),
            report: "[array is too long: must have at most 30 elements but instance has 31 \
                     elements]"
                .to_string(),
        },
        FindingCase {
            label: "BatchUpdateRecommendationStatus requestEntries past their own ceiling",
            target: "/batch-update-recommendation-status",
            body: json!({
                "appArn": app_arn.clone(),
                "requestEntries": (1..=51).map(request_entry).collect::<Vec<Value>>(),
            }),
            report: "[array is too long: must have at most 50 elements but instance has 51 \
                     elements]"
                .to_string(),
        },
        FindingCase {
            label: "RejectResourceGroupingRecommendations entries under their element floor",
            target: "/reject-resource-grouping-recommendations",
            body: json!({"appArn": app_arn.clone(), "entries": []}),
            report: "[array is too short: must have at least 1 elements but instance has 0 \
                     elements]"
                .to_string(),
        },
        FindingCase {
            label: "CreateResiliencyPolicy rtoInSecs under its modelled range floor",
            target: "/create-resiliency-policy",
            body: json!({
                "policyName": "range-floor-policy",
                "tier": "Critical",
                "policy": negative_rto,
            }),
            report: "[numeric instance is lower than the required minimum (minimum: 0, found: \
                     -1), format attribute \"int32\" not supported]"
                .to_string(),
        },
        FindingCase {
            label: "ListAppVersions maxResults under its modelled range floor",
            target: "/list-app-versions",
            body: json!({"appArn": app_arn.clone(), "maxResults": 0}),
            report: "[numeric instance is lower than the required minimum (minimum: 1, found: \
                     0), format attribute \"int32\" not supported]"
                .to_string(),
        },
        FindingCase {
            label: "ListAppVersions maxResults past its modelled range ceiling",
            target: "/list-app-versions",
            body: json!({"appArn": app_arn.clone(), "maxResults": 101}),
            report: "[numeric instance is greater than the required maximum (maximum: 100, \
                     found: 101), format attribute \"int32\" not supported]"
                .to_string(),
        },
        FindingCase {
            label: "CreateApp assessmentSchedule outside its modelled value set",
            target: "/create-app",
            body: json!({"name": "schedule-set-app", "assessmentSchedule": "Hourly"}),
            report: format!(
                "[instance value (\"Hourly\") not found in enum (possible values: [{}])]",
                ASSESSMENT_SCHEDULE_VALUES
                    .iter()
                    .map(|value| format!("\"{value}\""))
                    .collect::<Vec<String>>()
                    .join(",")
            ),
        },
        FindingCase {
            label: "CreateApp tags past their modelled entry maximum",
            target: "/create-app",
            body: json!({"name": "tag-ceiling-app", "tags": overlarge_tags}),
            report: "[object has too many properties (found 51 but schema requires at most \
                     50)]"
                .to_string(),
        },
    ];

    for case in cases {
        let refused = post(&router, case.target, &case.body).await;
        refused.refused(case.label, 400, "ValidationException");
        let actual = message(&refused);
        assert_eq!(
            actual, case.report,
            "case {:?}: expected the validator's findings {:?}, got {actual:?}",
            case.label, case.report
        );
        assert!(
            !actual.contains("validation error") && !actual.contains("at '"),
            "case {:?}: the report states findings, never the counted envelope or a member \
             path, got {actual:?}",
            case.label
        );
    }
}

/// A refusal the validator states no finding for keeps the framework's whole wording rather
/// than being reported half in one voice and half in the other: a `@required` member the
/// request left out, which a JSON Schema states about the OBJECT as the properties it is
/// missing — named as the schema spells them, which the refusal seam is not handed.
#[tokio::test]
async fn a_violation_with_no_finding_keeps_the_framework_wording() {
    let router = emulator();

    for (case, target, body) in [
        (
            "a required member the request left out",
            "/create-app",
            json!({"description": "no name at all"}),
        ),
        (
            "a second required member left out, on another operation",
            "/describe-app",
            json!({}),
        ),
    ] {
        let refused = post(&router, target, &body).await;
        refused.refused(case, 400, "ValidationException");
        let actual = message(&refused);
        assert!(
            actual.contains("validation error") && !actual.starts_with('['),
            "case {case:?}: expected the framework's validation wording, got {actual:?}"
        );
    }
}

/// An `appArn` nothing is stored under is the SAME sentence from every operation that
/// resolves one — whether the application was never created or has been deleted.
#[tokio::test]
async fn an_unknown_app_arn_is_the_same_not_found_sentence_everywhere() {
    let router = emulator();
    let deleted = create_an_app(&router, "app-to-delete").await;
    post(&router, "/delete-app", &json!({"appArn": deleted.clone()}))
        .await
        .ok("deleting the application");
    let never_minted = unknown_app_arn("11111111-1111-4111-8111-111111111111");

    for app_arn in [never_minted, deleted] {
        for (case, target, body) in [
            ("DescribeApp", "/describe-app", json!({"appArn": app_arn})),
            ("DeleteApp", "/delete-app", json!({"appArn": app_arn})),
            (
                "UpdateApp",
                "/update-app",
                json!({"appArn": app_arn, "description": "anything"}),
            ),
            (
                "ListAppVersions",
                "/list-app-versions",
                json!({"appArn": app_arn}),
            ),
            (
                "PublishAppVersion",
                "/publish-app-version",
                json!({"appArn": app_arn}),
            ),
            (
                "DescribeAppVersionTemplate",
                "/describe-app-version-template",
                json!({"appArn": app_arn, "appVersion": "draft"}),
            ),
            (
                "ListAppVersionResources",
                "/list-app-version-resources",
                json!({"appArn": app_arn, "appVersion": "draft"}),
            ),
            (
                "ResolveAppVersionResources",
                "/resolve-app-version-resources",
                json!({"appArn": app_arn, "appVersion": "draft"}),
            ),
            (
                "StartAppAssessment",
                "/start-app-assessment",
                json!({
                    "appArn": app_arn,
                    "appVersion": "release",
                    "assessmentName": "probe-assessment",
                }),
            ),
            (
                "CreateAppVersionAppComponent",
                "/create-app-version-app-component",
                json!({"appArn": app_arn, "name": "probe-tier", "type": "AWS::ResilienceHub::ComputeAppComponent"}),
            ),
            (
                "CreateAppVersionResource",
                "/create-app-version-resource",
                json!({
                    "appArn": app_arn,
                    "logicalResourceId": {"identifier": "Probe"},
                    "physicalResourceId": "probe",
                    "resourceType": "AWS::SQS::Queue",
                    "appComponents": ["probe-tier"],
                }),
            ),
        ] {
            let refused = post(&router, target, &body).await;
            refused.refused(case, 404, "ResourceNotFoundException");
            let expected = format!("App not found for appArn {app_arn}");
            let actual = message(&refused);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// A `policyArn` nothing is stored under is the SAME sentence from every operation
/// that resolves one.
#[tokio::test]
async fn an_unknown_policy_arn_is_the_same_not_found_sentence_everywhere() {
    let router = emulator();
    let deleted = create_a_policy(&router, "policy-to-delete").await;
    post(
        &router,
        "/delete-resiliency-policy",
        &json!({"policyArn": deleted.clone()}),
    )
    .await
    .ok("deleting the policy");
    let never_minted = unknown_policy_arn("22222222-2222-4222-8222-222222222222");

    for policy_arn in [never_minted, deleted] {
        for (case, target, body) in [
            (
                "DescribeResiliencyPolicy",
                "/describe-resiliency-policy",
                json!({"policyArn": policy_arn}),
            ),
            (
                "DeleteResiliencyPolicy",
                "/delete-resiliency-policy",
                json!({"policyArn": policy_arn}),
            ),
            (
                "UpdateResiliencyPolicy",
                "/update-resiliency-policy",
                json!({"policyArn": policy_arn, "policyDescription": "anything"}),
            ),
        ] {
            let refused = post(&router, target, &body).await;
            refused.refused(case, 404, "ResourceNotFoundException");
            let expected = format!("ResiliencyPolicy {policy_arn} not found");
            let actual = message(&refused);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// The attach-failure sentence, transcribed here from the service's own fixed text
/// so that a drift in how a handler words it fails this suite: the sentence
/// TERMINATES with a period followed by a single apostrophe, and only the policy ARN
/// (twice) and the application's name are interpolated.
fn attach_failure_message(policy_arn: &str, app_name: &str) -> String {
    format!(
        "Cannot attach policy {policy_arn} to app {app_name}. \
         Policy {policy_arn} does not exist.'"
    )
}

/// A create or update that cannot ATTACH the policy it names states the attach
/// failure and names the application as well as the policy — and stores nothing.
///
/// The table spans what the sentence interpolates: the application name's form
/// (hyphenated, underscored, the shortest and the widest `EntityName` admits) and the
/// policy ARN's resource id. The fixed text around them is the same for every row.
#[tokio::test]
async fn a_policy_that_cannot_be_attached_names_the_application() {
    let router = emulator();

    // 60 characters: `EntityName`'s `[A-Za-z0-9]` head plus the 59 tail characters
    // its `{1,59}` admits — the widest name the refusal can echo.
    let widest = format!("a{}", "b".repeat(59));
    // CreateApp: the application is named by the `name` the request carried, since
    // nothing was minted for it.
    for (case, name, policy_id) in [
        (
            "a policy id nothing minted",
            "attach-create-one".to_string(),
            "33333333-3333-4333-8333-333333333333",
        ),
        (
            "an underscored app name and another policy id",
            "attach_create_two".to_string(),
            "44444444-4444-4444-8444-444444444444",
        ),
        (
            "the shortest name EntityName admits",
            "ab".to_string(),
            "66666666-6666-4666-8666-666666666666",
        ),
        (
            "the widest name EntityName admits",
            widest,
            "77777777-7777-4777-8777-777777777777",
        ),
    ] {
        let policy_arn = unknown_policy_arn(policy_id);
        let refused = post(
            &router,
            "/create-app",
            &json!({"name": name, "policyArn": policy_arn}),
        )
        .await;
        refused.refused(case, 404, "ResourceNotFoundException");
        let expected = attach_failure_message(&policy_arn, &name);
        let actual = message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // Nothing was stored for the refused create: the name is still free, so the
        // same create without a policy succeeds.
        let created = post(&router, "/create-app", &json!({"name": name})).await;
        created.ok(case);
    }

    // UpdateApp: the application exists, and is named by the name it answers to. Both
    // ways a policy ARN can resolve to nothing are covered — never minted, and
    // deleted since.
    let deleted = create_a_policy(&router, "attach-policy-deleted").await;
    post(
        &router,
        "/delete-resiliency-policy",
        &json!({"policyArn": deleted.clone()}),
    )
    .await
    .ok("deleting the policy");

    for (case, name, policy_arn) in [
        (
            "UpdateApp with a policy nothing minted",
            "attach-update-app",
            unknown_policy_arn("55555555-5555-4555-8555-555555555555"),
        ),
        (
            "UpdateApp with a policy deleted since",
            "attach_update_app_2",
            deleted,
        ),
    ] {
        let app_arn = create_an_app(&router, name).await;
        let refused = post(
            &router,
            "/update-app",
            &json!({"appArn": app_arn, "policyArn": policy_arn}),
        )
        .await;
        refused.refused(case, 404, "ResourceNotFoundException");
        let expected = attach_failure_message(&policy_arn, name);
        let actual = message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The refused update changed nothing: the application still carries no policy.
        let described = post(&router, "/describe-app", &json!({"appArn": app_arn})).await;
        assert!(
            described.ok(case)["app"]["policyArn"].is_null(),
            "case {case:?}: expected the application to carry no policy, got {:?}",
            described.body
        );
    }
}

/// A `CreateApp` whose `name` another application already answers to is refused with
/// the duplicate-name conflict, naming the NAME the request asked for.
#[tokio::test]
async fn a_name_already_taken_is_refused_with_the_duplicate_name_conflict() {
    let router = emulator();
    // 60 characters: `EntityName`'s `[A-Za-z0-9]` head plus the 59 tail characters
    // its `{1,59}` admits — the widest name a duplicate can be reported for.
    let widest = format!("a{}", "b".repeat(59));

    for name in [
        "duplicate-app".to_string(),
        "duplicate_app_2".to_string(),
        "ab".to_string(),
        widest,
    ] {
        post(&router, "/create-app", &json!({"name": name}))
            .await
            .ok(&name);
        let refused = post(&router, "/create-app", &json!({"name": name})).await;
        refused.refused(&name, 409, "ConflictException");
        let expected = format!("App with name {name} already exists.");
        let actual = message(&refused);
        assert_eq!(
            actual, expected,
            "case {name:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            actual.chars().count() <= MAX_MESSAGE_LENGTH,
            "case {name:?}: expected a message within the modelled {MAX_MESSAGE_LENGTH} \
             characters, got {}",
            actual.chars().count()
        );
    }
}

/// A resource the app template already holds is refused with the duplicate-resource
/// conflict, naming the resource by the id the template addresses it by and stating
/// the remediation — and the template still holds exactly the resources that were
/// created.
#[tokio::test]
async fn a_resource_already_in_the_template_is_refused_with_the_duplicate_conflict() {
    let router = emulator();
    let app_arn = create_an_app(&router, "duplicate-resource-app").await;

    // Each row differs in what the template addresses the resource by: a name the
    // caller chose, a name it chose for a resource whose physical id is an ARN, and
    // no name at all — in which case the logical identifier is the id it is held
    // under.
    for (case, body, expected_id) in [
        (
            "a named resource re-added",
            json!({
                "appArn": app_arn,
                "resourceName": "first-resource",
                "logicalResourceId": {"identifier": "FirstResource"},
                "physicalResourceId": "first-queue",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["queue-tier"],
            }),
            "first-resource",
        ),
        (
            "a named resource whose physical id is an ARN",
            json!({
                "appArn": app_arn,
                "resourceName": "second-resource",
                "logicalResourceId": {"identifier": "SecondResource"},
                "physicalResourceId": "arn:aws:sqs:us-east-1:000000000000:second-queue",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["queue-tier"],
            }),
            "second-resource",
        ),
        (
            "an unnamed resource, held under its logical identifier",
            json!({
                "appArn": app_arn,
                "logicalResourceId": {"identifier": "ThirdResource"},
                "physicalResourceId": "third-queue",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["queue-tier"],
            }),
            "ThirdResource",
        ),
    ] {
        post(&router, "/create-app-version-resource", &body)
            .await
            .ok(case);

        let refused = post(&router, "/create-app-version-resource", &body).await;
        refused.refused(case, 409, "ConflictException");
        let expected = format!(
            "Resource with id {expected_id} exists in the current app template. Please update \
             the the app template to remove the duplicated resource."
        );
        let actual = message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // A second resource taking a NAME the template already holds is the same
    // refusal, naming that name: the id is what the template addresses, whichever
    // member of the request carried it.
    let taking_a_held_name = json!({
        "appArn": app_arn,
        "resourceName": "first-resource",
        "logicalResourceId": {"identifier": "FourthResource"},
        "physicalResourceId": "fourth-queue",
        "resourceType": "AWS::SQS::Queue",
        "appComponents": ["queue-tier"],
    });
    let refused = post(&router, "/create-app-version-resource", &taking_a_held_name).await;
    refused.refused("a held name under another logical id", 409, "ConflictException");
    let expected = "Resource with id first-resource exists in the current app template. Please \
                    update the the app template to remove the duplicated resource.";
    let actual = message(&refused);
    assert_eq!(
        actual, expected,
        "case {:?}: expected {expected:?}, got {actual:?}",
        "a held name under another logical id"
    );

    // The refused creates stored nothing: the draft holds one resource per
    // successful create and no more. Read the way a client reads an app version's
    // resources — resolve, then list against that resolution.
    post(
        &router,
        "/resolve-app-version-resources",
        &json!({"appArn": app_arn, "appVersion": "draft"}),
    )
    .await
    .ok("resolve the draft");
    let listed = post(
        &router,
        "/list-app-version-resources",
        &json!({"appArn": app_arn, "appVersion": "draft"}),
    )
    .await;
    let resources = listed.ok("the draft's resources")["physicalResources"]
        .as_array()
        .expect("a list of physical resources");
    assert_eq!(
        resources.len(),
        3,
        "case {:?}: expected the three created resources, got {resources:?}",
        "the draft's resources"
    );
}

/// The modelled members of each error shape this service refuses with
/// (`smithy_query(query="shape",shape="ResourceNotFoundException,ConflictException,\
/// ValidationException")`): `ResourceNotFoundException` and `ConflictException` carry
/// `message`, `resourceId` and `resourceType`; `ValidationException` carries `message`.
/// A failure's body carries those members and nothing else: the shape DISCRIMINATOR is not
/// among them — it belongs to the AWS JSON protocol family, which names the shape in the body
/// because it publishes no error-type header — so its ABSENCE is asserted separately.
fn modelled_members(error_class: &str) -> &'static [&'static str] {
    match error_class {
        "ResourceNotFoundException" | "ConflictException" => {
            &["message", "resourceId", "resourceType"]
        }
        "ValidationException" => &["message"],
        other => panic!("no modelled member list for {other:?}"),
    }
}

/// A failure this service answers names its error class in the `x-amzn-errortype` header AND
/// in the body's `__type` discriminator, beside the error shape's own modelled members and
/// nothing else.
///
/// The rows span what the rule generalises over: which operation answered, which error class
/// it answered with (404 `ResourceNotFoundException`, 409 `ConflictException`, 400
/// `ValidationException`), which kind of resource did not resolve (an application, a
/// resiliency policy, a metrics export), and which member of the request did not (`appArn`,
/// `policyArn`, `metricsExportId`, `name`, `appVersion`).
#[tokio::test]
async fn an_error_document_names_its_class_in_the_header_and_in_the_body() {
    let router = emulator();
    let unknown_app = unknown_app_arn("88888888-8888-4888-8888-888888888888");
    let unknown_policy = unknown_policy_arn("99999999-9999-4999-8999-999999999999");
    // The conflict row needs the name to be taken, and the assessment row an application
    // to assess.
    let taken = "error-document-app";
    let app_arn = create_an_app(&router, taken).await;

    let rows: [(&str, &str, Value, u16, &str); 6] = [
        (
            "DescribeApp of an appArn nothing is stored under",
            "/describe-app",
            json!({"appArn": unknown_app}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "StartResourceGroupingRecommendationTask of that same appArn",
            "/start-resource-grouping-recommendation-task",
            json!({"appArn": unknown_app}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "DescribeResiliencyPolicy of a policyArn nothing is stored under",
            "/describe-resiliency-policy",
            json!({"policyArn": unknown_policy}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "DescribeMetricsExport of a metricsExportId no export was started under",
            "/describe-metrics-export",
            json!({"metricsExportId": "77777777-7777-4777-8777-777777777777"}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "CreateApp whose name another application already answers to",
            "/create-app",
            json!({"name": taken}),
            409,
            "ConflictException",
        ),
        (
            "StartAppAssessment of the draft, which cannot be assessed",
            "/start-app-assessment",
            json!({
                "appArn": app_arn,
                "appVersion": "draft",
                "assessmentName": "error-document-assessment",
            }),
            400,
            "ValidationException",
        ),
    ];

    for (case, path, body, status, class) in rows {
        let refused = post(&router, path, &body).await;
        // The class travels in `x-amzn-errortype`, which is what `refused` reads.
        refused.refused(case, status, class);

        let document = refused.body.as_object().unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a JSON error document, got {:?}",
                refused.body
            )
        });
        assert_eq!(
            document.get(SHAPE_DISCRIMINATOR).and_then(Value::as_str),
            Some(class),
            "case {case:?}: expected the body to name {class:?} in its {SHAPE_DISCRIMINATOR:?} \
             member, got {:?}",
            refused.body
        );
        let modelled = modelled_members(class);
        for member in document.keys() {
            assert!(
                modelled.contains(&member.as_str()) || member == SHAPE_DISCRIMINATOR,
                "case {case:?}: expected the discriminator and only {class}'s modelled members \
                 {modelled:?}, got the member {member:?} ({:?})",
                refused.body
            );
        }
        let stated = message(&refused);
        assert!(
            !stated.is_empty(),
            "case {case:?}: expected the refusal to state its message member, got {:?}",
            refused.body
        );
        assert!(
            stated.chars().count() <= MAX_MESSAGE_LENGTH,
            "case {case:?}: expected a message within the modelled {MAX_MESSAGE_LENGTH} \
             characters, got {}",
            stated.chars().count()
        );
    }
}

/// The same rule over a failure NO operation answered: a request this service claimed that
/// names no modelled operation is rendered by the generated definition's own renderer, and its
/// body names its error shape in the discriminator too — the rule is about this service's
/// wire, not about which layer wrote the response.
///
/// The second half is the class no service seam chooses the document of: the refusal the
/// dispatch walk renders BEFORE any handler runs, from the framework's pre-dispatch envelope.
/// Its status, its class and its sentence ARE this service's and are asserted as such, and the
/// document it carries is the same pair every other failure of this wire carries: the
/// discriminator naming the class, and the sentence.
#[tokio::test]
async fn a_failure_no_operation_answered_names_its_class_in_the_body_too() {
    let router = emulator();

    // A method this model binds no operation under, on a path of this service's own space
    // (`/describe-app` is bound POST-only): claimed by this service, resolving to no modelled
    // operation.
    let unrouted = get(&router, "/describe-app").await;
    let case = "GET of a path this model binds only POST under";
    assert_eq!(
        unrouted.status, 501,
        "case {case:?}: expected the routing failure this REST envelope renders, got {} {:?}",
        unrouted.status, unrouted.body
    );
    let document = unrouted.body.as_object().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a JSON error document, got {:?}",
            unrouted.body
        )
    });
    let named = document
        .get(SHAPE_DISCRIMINATOR)
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        !named.is_empty(),
        "case {case:?}: expected the body to name its error shape in {SHAPE_DISCRIMINATOR:?}, \
         got {:?}",
        unrouted.body
    );
    assert_eq!(
        named, unrouted.error_code,
        "case {case:?}: expected the body and the header to name one shape, got {named:?} beside \
         {:?}",
        unrouted.error_code
    );

    let case = "DescribeApp leaving out the required appArn, refused before any handler ran";
    let refused = post(&router, "/describe-app", &json!({})).await;
    refused.refused(case, 400, "ValidationException");
    let stated = message(&refused);
    assert!(
        !stated.is_empty(),
        "case {case:?}: expected the refusal to state its message member, got {:?}",
        refused.body
    );
    assert!(
        stated.chars().count() <= MAX_MESSAGE_LENGTH,
        "case {case:?}: expected a message within the modelled {MAX_MESSAGE_LENGTH} \
         characters, got {}",
        stated.chars().count()
    );
    // What that envelope carries is what every other failure of this wire carries: the
    // discriminator naming the class the header names, and the sentence.
    let document = refused.body.as_object().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a JSON error document, got {:?}",
            refused.body
        )
    });
    let mut members: Vec<&str> = document.keys().map(String::as_str).collect();
    members.sort_unstable();
    assert_eq!(
        members,
        [SHAPE_DISCRIMINATOR, "message"],
        "case {case:?}: expected the discriminator beside the sentence, got {:?}",
        refused.body
    );
    assert_eq!(
        document.get(SHAPE_DISCRIMINATOR).and_then(Value::as_str),
        Some(refused.error_code.as_str()),
        "case {case:?}: expected the body and the header to name one shape, got {:?}",
        refused.body
    );
}

/// The error shape's BARE NAME is the token both places carry: a 404 of this service is the
/// WHOLE document below — the discriminator spelled as the shape's name alone (never
/// `com.amazonaws.resiliencehub#ResourceNotFoundException`, never that name trailed by the
/// locator of the namespace declaring it, never absent), that shape's three modelled members
/// and nothing else, with the sentence's one variable part taken from the request.
///
/// The template is written out here rather than read from `crate::state`, so a change of
/// wording in the service cannot make this suite agree with it.
///
/// The rows span what the rule generalises over: which operation answered (a read, a task
/// start, a resolve, a listing, a delete), whether the request carries members beyond the
/// `appArn` that did not resolve, and which `appArn` value filled the sentence.
#[tokio::test]
async fn a_404_document_names_the_error_shape_by_its_bare_name_in_both_places() {
    let router = emulator();
    let first = unknown_app_arn("44444444-4444-4444-4444-444444444444");
    let second = unknown_app_arn("55555555-5555-4555-8555-555555555555");

    // (case, target, the request, the appArn that did not resolve)
    let rows: [(&str, &str, Value, &String); 5] = [
        (
            "DescribeApp of an appArn nothing is stored under",
            "/describe-app",
            json!({ "appArn": first }),
            &first,
        ),
        (
            "StartResourceGroupingRecommendationTask of the same appArn",
            "/start-resource-grouping-recommendation-task",
            json!({ "appArn": first }),
            &first,
        ),
        (
            "ResolveAppVersionResources of the same appArn",
            "/resolve-app-version-resources",
            json!({ "appArn": first, "appVersion": "draft" }),
            &first,
        ),
        (
            "ListAppVersionResources of another appArn nothing is stored under",
            "/list-app-version-resources",
            json!({ "appArn": second, "appVersion": "draft" }),
            &second,
        ),
        (
            "DeleteApp of that same other appArn",
            "/delete-app",
            json!({ "appArn": second }),
            &second,
        ),
    ];

    for (case, target, request, app_arn) in rows {
        let refused = post(&router, target, &request).await;
        // The class travels in `x-amzn-errortype`, which is what `refused` reads: the bare
        // shape name there too.
        refused.refused(case, 404, "ResourceNotFoundException");
        assert_eq!(
            refused.body,
            json!({
                SHAPE_DISCRIMINATOR: "ResourceNotFoundException",
                "message": format!("App not found for appArn {app_arn}"),
                "resourceId": app_arn,
                "resourceType": "App",
            }),
            "case {case:?}: expected the refusal document AWS serializes for this class, \
             got {:?}",
            refused.body
        );
    }
}

/// The SAME rule over the error classes a 404 is not: the WHOLE body of a 409 and of a 400 this
/// service answers is the discriminator naming the error shape by the one token the
/// `x-amzn-errortype` header carries, that shape's own modelled members — the 409 attributes a
/// resource, the 400 does not — and nothing else.
///
/// It is the companion of the 404 suite above: together they pin the document of every error
/// class this service answers, which is what a client that resolves the class from the body
/// rather than from the header reads. The sentences are written out here rather than read from
/// `crate::state`, so a change of wording in the service cannot make this suite agree with it.
///
/// The rows span what the rule generalises over: the status the refusal is rendered under, the
/// error class, whether that shape attributes a resource, which operation answered, and which
/// application the conflict names.
#[tokio::test]
async fn a_409_and_a_400_document_carry_that_token_and_only_their_modelled_members() {
    let router = emulator();
    let taken = "document-rule-app";
    let app_arn = create_an_app(&router, taken).await;
    let also_taken = "document-rule-app-2";
    let second_arn = create_an_app(&router, also_taken).await;

    // (case, target, the request, the status, the class, the document that class carries)
    let rows: [(&str, &str, Value, u16, &str, Value); 3] = [
        (
            "CreateApp whose name another application already answers to",
            "/create-app",
            json!({ "name": taken }),
            409,
            "ConflictException",
            json!({
                SHAPE_DISCRIMINATOR: "ConflictException",
                "message": format!("App with name {taken} already exists."),
                "resourceId": app_arn,
                "resourceType": "App",
            }),
        ),
        (
            "StartAppAssessment of the draft, which this operation does not assess",
            "/start-app-assessment",
            json!({
                "appArn": app_arn,
                "appVersion": "draft",
                "assessmentName": "document-rule-assessment",
            }),
            400,
            "ValidationException",
            json!({
                SHAPE_DISCRIMINATOR: "ValidationException",
                "message": "AppAssessment version draft is invalid, must be release",
            }),
        ),
        (
            "CreateApp whose name a SECOND application already answers to",
            "/create-app",
            json!({ "name": also_taken }),
            409,
            "ConflictException",
            json!({
                SHAPE_DISCRIMINATOR: "ConflictException",
                "message": format!("App with name {also_taken} already exists."),
                "resourceId": second_arn,
                "resourceType": "App",
            }),
        ),
    ];

    for (case, target, request, status, class, document) in rows {
        let refused = post(&router, target, &request).await;
        // The class travels in `x-amzn-errortype`, which is what `refused` reads: the same
        // token the body's discriminator carries.
        refused.refused(case, status, class);
        assert_eq!(
            refused.body, document,
            "case {case:?}: expected the refusal document AWS serializes for this class, \
             got {:?}",
            refused.body
        );
    }
}


