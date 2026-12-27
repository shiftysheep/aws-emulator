// SPDX-License-Identifier: CC0-1.0

//! How this service answers an `Arn` that cannot name a notification rule of this account.
//!
//! The RULE: a request that addresses a resource by ARN is AUTHORIZED on that resource
//! ahead of being validated or looked up, so an `Arn` is judged first by the RESOURCE TYPE
//! it names. A value naming any other type — another service's resource, or another
//! resource type of this one — is outside every grant a policy for these actions can carry,
//! so it is refused HTTP 403 `AccessDeniedException` stating the submitted ARN, and nothing
//! of the rule store is revealed: the answer is the same whether or not a rule of that id
//! exists. Only a value naming NO resource at all, or naming a notification rule in a form
//! `NotificationRuleArn`'s `@pattern`
//! (`^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`)
//! excludes, is the malformed parameter it is — HTTP 400 `ValidationException` in this
//! service's one wording for a constraint refusal, the same answer every other constrained
//! member of this service gets. A handler judges nothing else about the member, and the
//! answer a WELL-FORMED ARN naming no rule gets is each operation's own absence answer.
//!
//! Each suite asserts that rule over a TABLE: the rows differ in WHICH field of the ARN
//! form the value breaks (the resource type, the service namespace, the partition, the
//! region, the account, the resource prefix, trailing whitespace inside the id, no ARN at
//! all) crossed with every operation that carries the member, rather than pinning the one
//! malformed value an issue happened to quote.
//!
//! "Every operation that carries the member" includes the one that carries it somewhere
//! other than the JSON body: `UntagResource` binds `Arn` to `@httpLabel` and `TagKeys` to
//! `@httpQuery` (`POST /untagResource/{Arn}`), so the value under test travels in the
//! request URI and its refusal travels a different plumbing path from the body-carried
//! rows — the binding changes where the value is read from, never when it is judged.
//! Each row therefore builds a request LINE as well as a body.
//!
//! The harness (`Emulator`, `error_code`, `message`, `string`, …) is the one
//! `notification_rule_lifecycle` already builds: one shared engine behind the same
//! `MultiServiceRouter` dispatch the emulator serves production requests with; the
//! `UntagResource` request line is the one `list_tags_for_resource` already builds.
//!
//! The last suite asserts the other side of that one rule: because a value that cannot name
//! a rule is refused before anything is looked up, a rule is only ever MINTED under an ARN
//! the service goes on to serve — whatever region the creating request's credential scope
//! names.

use serde_json::{json, Value};
use service_com_amazonaws_codestarnotifications_codestarnotifications_20191015 as codestar;

use crate::delete_target::listed_addresses;
use crate::list_tags_for_resource::untag_path;
use crate::notification_rule_lifecycle::{error_code, message, string, Emulator};
use crate::tag_resource::{over_tag_limit_message, reserved_message};

/// The region every call in this suite is signed for.
const REGION: &str = "us-east-1";

/// A target address used wherever an operation needs one.
const TARGET: &str = "arn:aws:sns:us-east-1:123456789012:authz-topic";

/// A well-formed `CreateNotificationRule` body.
fn create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": [{ "TargetType": "SNS", "TargetAddress": TARGET }],
    })
}

/// The expression `NotificationRuleArn` carries, as the model spells it
/// (`smithy_query(query="shape",shape="NotificationRuleArn")`): the one every `Arn` member
/// of this service targets, and the one a constraint clause advertises for it.
const RULE_ARN_PATTERN: &str =
    r"^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$";

/// The whole 400 text a value outside that expression earns: this service's envelope over
/// the one clause, which names the member path, quotes the submitted value (the model does
/// not mark `NotificationRuleArn` `@sensitive`) and advertises the expression.
fn pattern_refusal(arn: &str) -> String {
    format!(
        "1 validation error detected: Value '{arn}' at 'arn' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {RULE_ARN_PATTERN}"
    )
}

/// The whole 403 text an ARN naming a resource no policy for these actions can grant earns:
/// fixed text either side of ONE slot, the `Arn` exactly as submitted.
pub(crate) fn permissions_refusal(arn: &str) -> String {
    format!(
        "You don't have sufficient permissions to perform operations on the following \
         resource: {arn}. For more information, see the notifications feature documentation \
         in the user guide for the Developer Tools console."
    )
}

/// Which of the two refusals a value that cannot name a notification rule earns — the
/// status, the wire code and the whole text of each, in one place, so a row states only
/// which class it expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The value names a resource type these actions cannot be granted on.
    NotAuthorized,
    /// The value names no resource at all, or names a rule in a form the expression excludes.
    Malformed,
}

impl Refusal {
    /// The HTTP status the class answers with, as the model gives its error shape.
    fn status(self) -> u16 {
        match self {
            Self::NotAuthorized => 403,
            Self::Malformed => 400,
        }
    }

    /// The wire error code a client branches on.
    fn code(self) -> &'static str {
        match self {
            Self::NotAuthorized => "AccessDeniedException",
            Self::Malformed => "ValidationException",
        }
    }

    /// The whole text the class states for `arn`.
    fn message(self, arn: &str) -> String {
        match self {
            Self::NotAuthorized => permissions_refusal(arn),
            Self::Malformed => pattern_refusal(arn),
        }
    }
}

/// Every operation of this service that names a notification rule by ARN — the whole set
/// whose input carries `NotificationRuleArn`, which is the set this judgement holds for —
/// each sent with a request that is otherwise well formed, so the ARN is the only thing
/// under test.
const RULE_ARN_OPERATIONS: &[(&str, &str)] = &[
    ("DescribeNotificationRule", "/describeNotificationRule"),
    ("DeleteNotificationRule", "/deleteNotificationRule"),
    ("UpdateNotificationRule", "/updateNotificationRule"),
    ("Subscribe", "/subscribe"),
    ("Unsubscribe", "/unsubscribe"),
    ("TagResource", "/tagResource"),
    ("ListTagsForResource", "/listTagsForResource"),
    ("UntagResource", "/untagResource"),
];

/// The request each of those operations sends for `arn`: the request LINE (the URI path,
/// with whatever the operation binds into it) and the JSON body.
fn request_for(path: &str, arn: &str) -> (String, Value) {
    match path {
        "/updateNotificationRule" => (
            path.to_string(),
            json!({ "Arn": arn, "Status": "DISABLED" }),
        ),
        "/subscribe" => (
            path.to_string(),
            json!({
                "Arn": arn,
                "Target": { "TargetType": "SNS", "TargetAddress": TARGET },
            }),
        ),
        "/unsubscribe" => (
            path.to_string(),
            json!({ "Arn": arn, "TargetAddress": TARGET }),
        ),
        "/tagResource" => (
            path.to_string(),
            json!({ "Arn": arn, "Tags": { "team": "dev" } }),
        ),
        // The one operation that carries neither member in the body: the ARN is a path
        // segment and the keys are the query string, so the whole request is its line.
        "/untagResource" => (untag_path(arn, &["team"]), json!({})),
        _ => (path.to_string(), json!({ "Arn": arn })),
    }
}

/// The forms a value can take that cannot name a notification rule, each breaking ONE field
/// of the ARN form, with the refusal each earns. `id` is the rule id of a rule that really
/// exists, so nothing in a row depends on the resource being absent.
///
/// Which refusal a row earns follows the one rule: the ARN's TYPE fields (the service
/// namespace and the resource type) decide whether any grant can reach the resource, so a
/// row breaking one of those is an authorization failure, while a row breaking a field that
/// only PLACES the resource (the partition, the region, the account) — or that names no
/// resource at all, which is every value the shared ARN parse does not read as one — leaves
/// a malformed identifier.
fn malformed_forms(id: &str) -> Vec<(String, String, Refusal)> {
    vec![
        (
            "the resource-type segment is not notificationrule".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:wrongsegment/{id}"),
            Refusal::NotAuthorized,
        ),
        (
            "another service's namespace".to_string(),
            format!("arn:aws:codepipeline:{REGION}:000000000000:notificationrule/{id}"),
            Refusal::NotAuthorized,
        ),
        (
            "no resource prefix at all".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:{id}"),
            Refusal::NotAuthorized,
        ),
        (
            "another resource type of this service".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:target/{id}"),
            Refusal::NotAuthorized,
        ),
        (
            "a partition that is not an aws one".to_string(),
            format!("arn:notaws:codestar-notifications:{REGION}:000000000000:notificationrule/{id}"),
            Refusal::Malformed,
        ),
        (
            "an empty region".to_string(),
            format!("arn:aws:codestar-notifications::000000000000:notificationrule/{id}"),
            Refusal::Malformed,
        ),
        (
            "an account that is not twelve digits".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:12345:notificationrule/{id}"),
            Refusal::Malformed,
        ),
        (
            "an account that is not digits at all".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:00000000000a:notificationrule/{id}"),
            Refusal::Malformed,
        ),
        (
            "an id that ends on whitespace".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:notificationrule/{id} "),
            Refusal::Malformed,
        ),
        (
            "not an ARN at all".to_string(),
            "not-an-arn".to_string(),
            Refusal::Malformed,
        ),
        (
            "too few ARN fields".to_string(),
            "arn:aws:codestar-notifications:notificationrule/x".to_string(),
            Refusal::Malformed,
        ),
        (
            "an empty resource field, which names no resource at all".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:"),
            Refusal::Malformed,
        ),
        (
            "an empty vendor field, which names no service's resource".to_string(),
            format!("arn:aws::{REGION}:000000000000:notificationrule/{id}"),
            Refusal::Malformed,
        ),
    ]
}

/// Values the modelled expression ADMITS, each one a field of the form spelled in a way a
/// field-by-field reading of the ARN is apt to get wrong. Every row is read off
/// `NotificationRuleArn`'s `@pattern`
/// (`smithy_query(query="shape",shape="NotificationRuleArn")`):
/// `^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`.
fn admitted_forms() -> Vec<(String, String)> {
    vec![
        (
            // `aws[^:\s]*`: the partition is any run of non-space, non-colon characters
            // after `aws`.
            "another partition".to_string(),
            "arn:aws-cn:codestar-notifications:cn-north-1:000000000000:notificationrule/admitted"
                .to_string(),
        ),
        (
            // `[^:\s]+`: the region field is any such run, whatever a region is named.
            "a region no partition publishes".to_string(),
            "arn:aws:codestar-notifications:x:000000000000:notificationrule/admitted".to_string(),
        ),
        (
            // `(.*\S)?`: the id may be empty, so the resource segment may end at the slash.
            "an empty rule id".to_string(),
            "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/".to_string(),
        ),
        (
            // `.*\S`: whitespace inside the id is admitted as long as the id ends on a
            // character that is not whitespace.
            "an id holding a space".to_string(),
            "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/two words"
                .to_string(),
        ),
        (
            // `.` matches the ARN field separator too, so the id may carry colons.
            "an id holding the ARN field separator".to_string(),
            "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/a:b:c"
                .to_string(),
        ),
        (
            // Nothing bounds the id's length in the expression.
            "a long id".to_string(),
            format!(
                "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/{}",
                "i".repeat(300)
            ),
        ),
    ]
}

/// RULE: an `Arn` is judged by the MODEL's expression once it names a notification rule of
/// this service, so a value the expression admits is served by the operation — its own
/// absence answer for a rule nothing created, never a refusal of the value itself.
///
/// The rows are the admitted forms above (the partition suffix, the region field, an empty
/// id, whitespace and the field separator inside an id, an unbounded length) crossed with a
/// body-carried reporting path, the `@httpLabel`-carried path, and the idempotent delete,
/// so neither where the value travels nor which operation reads it can key the answer.
#[tokio::test]
async fn an_arn_the_modelled_expression_admits_reaches_the_handler() {
    let emulator = Emulator::new();

    for (form, value) in admitted_forms() {
        // The two paths that report an absent rule, one taking the ARN in the body and one
        // in the request URI.
        for (operation, line, body) in [
            (
                "DescribeNotificationRule",
                "/describeNotificationRule".to_string(),
                json!({ "Arn": value }),
            ),
            (
                "UntagResource",
                untag_path(&value, &["team"]),
                json!({}),
            ),
        ] {
            let case = format!("{operation} with {form}");
            let (status, answered) = emulator.post(&line, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the handler's absence answer (404), got {status} \
                 with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ResourceNotFoundException",
                "case {case:?}: got {answered}"
            );
            assert_ne!(
                message(&answered),
                pattern_refusal(&value),
                "case {case:?}: an admitted value must not be refused for its form, got \
                 {answered}"
            );
        }

        // And the idempotent delete, which has no absence answer: it serves the ARN it was
        // given, which is only possible once the value has reached the handler.
        let case = format!("DeleteNotificationRule with {form}");
        let (status, deleted) = emulator
            .post("/deleteNotificationRule", &json!({ "Arn": value }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the idempotent delete to be served, got {status} with \
             {deleted}"
        );
        assert_eq!(
            string(&deleted, "Arn"),
            value,
            "case {case:?}: the delete answers for the ARN it was given, got {deleted}"
        );
    }
}

/// RULE: a value that cannot name a notification rule is refused by every operation that
/// names a rule by ARN, before anything is validated or looked up, and WHICH refusal it
/// earns is decided by the resource the value NAMES: HTTP 403 `AccessDeniedException`
/// stating the submitted ARN where the value names a resource type no policy for these
/// actions can grant, and HTTP 400 `ValidationException` naming the member, quoting the
/// submitted value and advertising the expression for every other field of the form the
/// value breaks.
#[tokio::test]
async fn an_arn_that_cannot_name_a_rule_is_refused_by_every_operation_that_takes_one() {
    let emulator = Emulator::new();

    // A rule that really exists, so a refusal cannot be mistaken for absence.
    let created = emulator
        .ok("seed", "/createNotificationRule", &create_body("authz-seed"))
        .await;
    let arn = string(&created, "Arn");
    let id = arn
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a rule ARN carries its id");

    for (form, value, refusal) in malformed_forms(&id) {
        for (operation, path) in RULE_ARN_OPERATIONS {
            let case = format!("{operation} with {form}");
            let (line, request) = request_for(path, &value);
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status,
                refusal.status(),
                "case {case:?}: expected {}, got {status} with {body}",
                refusal.status()
            );
            assert_eq!(
                error_code(&body),
                refusal.code(),
                "case {case:?}: got {body}"
            );
            let stated = message(&body);
            let expected = refusal.message(&value);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // Nothing above touched the rule that exists: it still describes, with the one target
    // it was created with.
    let described = emulator
        .ok("seed", "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        string(&described, "Name"),
        "authz-seed",
        "a refused call must not have changed the rule, got {described}"
    );
    assert_eq!(
        described
            .get("Targets")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "a refused call must not have changed the rule's targets, got {described}"
    );
    assert_eq!(
        string(&described, "Status"),
        "ENABLED",
        "a refused update must not have changed the status, got {described}"
    );
    assert!(
        described
            .get("Tags")
            .and_then(Value::as_object)
            .is_some_and(serde_json::Map::is_empty),
        "a refused tagging must not have tagged the rule, got {described}"
    );
}

/// RULE: the authorization refusal is taken BEFORE the store is read, so an ARN naming a
/// resource type no policy for these actions can grant earns the very same answer whether or
/// not a rule of that id exists — which is what keeps a caller from learning which rules an
/// account holds — while the id inside a rule ARN still describes.
///
/// The rows differ in whether the id names a rule that was created or one nothing ever
/// created, crossed with the resource types a grant cannot reach (another type of this
/// service, another service's namespace, no type segment at all) and with the two reporting
/// paths, so neither the id nor the operation can key the answer.
#[tokio::test]
async fn an_unauthorized_arn_reveals_nothing_about_which_rules_exist() {
    let emulator = Emulator::new();

    let created = emulator
        .ok("seed", "/createNotificationRule", &create_body("authz-probe"))
        .await;
    let arn = string(&created, "Arn");
    let held = arn
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a rule ARN carries its id");
    let absent = "0000000000000000000000000000000000000000".to_string();

    for (id_case, id) in [
        ("a rule that exists", &held),
        ("a rule nothing created", &absent),
    ] {
        for (type_case, value) in [
            (
                "another resource type of this service",
                format!("arn:aws:codestar-notifications:{REGION}:000000000000:wrongsegment/{id}"),
            ),
            (
                "another service's namespace",
                format!("arn:aws:codepipeline:{REGION}:000000000000:notificationrule/{id}"),
            ),
            (
                "no resource type at all",
                format!("arn:aws:codestar-notifications:{REGION}:000000000000:{id}"),
            ),
        ] {
            for (operation, path) in [
                ("DescribeNotificationRule", "/describeNotificationRule"),
                ("ListTagsForResource", "/listTagsForResource"),
            ] {
                let case = format!("{operation} on {type_case} of {id_case}");
                let (status, body) = emulator.post(path, &json!({ "Arn": value })).await;
                assert_eq!(
                    status, 403,
                    "case {case:?}: expected 403, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "AccessDeniedException",
                    "case {case:?}: got {body}"
                );
                let stated = message(&body);
                let expected = permissions_refusal(&value);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    // The controls the three-way distinction rests on: the id inside a rule ARN describes,
    // and a well-formed ARN of an id nothing created is the operation's own absence answer.
    let described = emulator
        .ok("seed", "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        string(&described, "Name"),
        "authz-probe",
        "the rule the refused calls named must still describe, got {described}"
    );
    let (status, missing) = emulator
        .post(
            "/describeNotificationRule",
            &json!({
                "Arn": format!(
                    "arn:aws:codestar-notifications:{REGION}:000000000000:notificationrule/{absent}"
                ),
            }),
        )
        .await;
    assert_eq!(
        status, 404,
        "a well-formed ARN naming no rule is reported absent, got {status} with {missing}"
    );
    assert_eq!(
        error_code(&missing),
        "ResourceNotFoundException",
        "a well-formed ARN naming no rule is reported absent, got {missing}"
    );
}

/// RULE: a WELL-FORMED rule ARN that names no rule is a different answer — each
/// operation's own, and never either refusal above. This is what the four-way distinction
/// (refused as unauthorized / refused as malformed / absent / served) rests on.
///
/// The rows differ in the form of the rule id the ARN carries, so the answer cannot be
/// keyed to one value.
#[tokio::test]
async fn a_well_formed_arn_no_rule_holds_is_not_answered_as_a_constraint_refusal() {
    let emulator = Emulator::new();

    // (operation, path, expected status, expected code)
    let expectations: &[(&str, &str, u16, &str)] = &[
        (
            "DescribeNotificationRule",
            "/describeNotificationRule",
            404,
            "ResourceNotFoundException",
        ),
        (
            "UpdateNotificationRule",
            "/updateNotificationRule",
            404,
            "ResourceNotFoundException",
        ),
        ("Subscribe", "/subscribe", 404, "ResourceNotFoundException"),
        ("TagResource", "/tagResource", 404, "ResourceNotFoundException"),
        (
            "ListTagsForResource",
            "/listTagsForResource",
            404,
            "ResourceNotFoundException",
        ),
        // The ARN travels in the URI here, so this row is also what shows the absence
        // answer of the label-carried path is the operation's own and not a refusal.
        (
            "UntagResource",
            "/untagResource",
            404,
            "ResourceNotFoundException",
        ),
        // Models no not-found error, so it states the absence in the one client error it
        // does model.
        ("Unsubscribe", "/unsubscribe", 400, "ValidationException"),
    ];

    for id in [
        "11111111-1111-4111-8111-111111111111",
        "r1",
        "a-notification-rule-id-of-some-length",
        "abcdef0123456789",
    ] {
        let arn =
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:notificationrule/{id}");
        for (operation, path, expected_status, expected_code) in expectations {
            let case = format!("{operation} on an absent {id}");
            let (line, request) = request_for(path, &arn);
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, *expected_status,
                "case {case:?}: expected {expected_status}, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                *expected_code,
                "case {case:?}: got {body}"
            );
            assert_ne!(
                message(&body),
                pattern_refusal(&arn),
                "case {case:?}: an absent rule is not reported as a constraint refusal, got \
                 {body}"
            );
        }

        // The idempotent delete answers for the ARN it was given, absent or not.
        let deleted = emulator
            .ok(
                "absent delete",
                "/deleteNotificationRule",
                &json!({ "Arn": arn }),
            )
            .await;
        assert_eq!(
            string(&deleted, "Arn"),
            arn,
            "case {id:?}: a delete of a well-formed absent ARN stays idempotent, got {deleted}"
        );
    }
}

/// RULE: the judgement is the ARN FORM's, not the region's — an ARN of this service's own
/// modelled form for ANOTHER region is served (nothing in the expression names a
/// region) and is then reported absent by the endpoint that does not hold it.
#[tokio::test]
async fn a_rule_arn_from_another_region_is_absent_rather_than_refused() {
    let emulator = Emulator::new();

    for (case, home, other) in [
        ("created in us-east-1", "us-east-1", "eu-west-1"),
        ("created in ap-south-1", "ap-south-1", "us-west-2"),
    ] {
        let (status, created) = emulator
            .post_in(
                home,
                "/createNotificationRule",
                // The name carries the region: a rule name is taken for the whole
                // account, so the next row cannot re-use this one's.
                &create_body(&format!("cross-region-{home}")),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must succeed, got {status} with {created}"
        );
        let arn = string(&created, "Arn");

        let (status, body) = emulator
            .post_in(other, "/describeNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: another region reports it absent, not refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: got {body}"
        );
    }
}

/// RULE: the `Arn` is judged FIRST — before an operation tests anything else the request
/// carries — so a value that cannot name a notification rule earns its own refusal even
/// when the rest of the request would itself be refused by the handler.
///
/// The rows are the two paths that take tag keys from a caller (one carrying them in the
/// body, one in the query string beside a `@httpLabel` ARN) crossed with the conditions
/// those keys would otherwise be refused for — the reserved key prefix and the per-rule
/// tag count bound, taken from the constant rather than a literal — so neither the path
/// the keys travel nor the refusal they would earn can displace the ARN's.
#[tokio::test]
async fn the_arn_is_judged_before_every_test_a_handler_applies() {
    let emulator = Emulator::new();
    let max = codestar::state::MAX_TAGS_PER_RULE;

    // A rule that really exists, so each row's key set can first be shown to earn its own
    // refusal when the ARN is one the service serves — without that, a refusal of the ARN
    // would say nothing about what the request was judged by first.
    let created = emulator
        .ok("seed", "/createNotificationRule", &create_body("authz-order"))
        .await;
    let seeded = string(&created, "Arn");

    let over_limit: Vec<String> = (0..=max).map(|index| format!("key-{index}")).collect();
    let over_limit: Vec<&str> = over_limit.iter().map(String::as_str).collect();

    // (case, the keys the request names, and the status, code and text those keys earn on
    // their own — the answer the ARN's refusal must displace)
    let key_sets: &[(&str, &[&str], u16, &str, String)] = &[
        (
            "a reserved key",
            &["aws:reserved"],
            400,
            "ValidationException",
            reserved_message(&["aws:reserved"]),
        ),
        (
            "more keys than one rule holds",
            &over_limit,
            400,
            "LimitExceededException",
            over_tag_limit_message(),
        ),
    ];

    // The two paths that take tag keys from a caller: one carrying them in the body beside
    // the ARN, one carrying them in the query string beside a `@httpLabel` ARN.
    fn requests_for(arn: &str, keys: &[&str]) -> Vec<(&'static str, String, Value)> {
        vec![
            (
                "TagResource",
                "/tagResource".to_string(),
                json!({
                    "Arn": arn,
                    "Tags": keys
                        .iter()
                        .map(|key| ((*key).to_string(), json!("v")))
                        .collect::<serde_json::Map<String, Value>>(),
                }),
            ),
            ("UntagResource", untag_path(arn, keys), json!({})),
        ]
    }

    for (keys_case, keys, own_status, own_code, own_message) in key_sets {
        // First: in form, on a rule that exists, the key set earns its own refusal — so
        // the row's keys really are a condition that answers for itself.
        for (operation, line, request) in requests_for(&seeded, keys) {
            let case = format!("{operation} on a rule that exists with {keys_case}");
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, *own_status,
                "case {case:?}: expected {own_status}, got {status} with {body}"
            );
            assert_eq!(error_code(&body), *own_code, "case {case:?}: got {body}");
            let stated = message(&body);
            assert_eq!(
                &stated, own_message,
                "case {case:?}: expected {own_message:?}, got {stated:?}"
            );
        }

        // Then: the same keys with an ARN the service cannot name a rule by are answered by
        // the ARN's own refusal, for every field of the form the value breaks — and the text
        // states the ARN, never the keys.
        for (form, value, refusal) in malformed_forms("11111111-1111-4111-8111-111111111111") {
            for (operation, line, request) in requests_for(&value, keys) {
                let case = format!("{operation} with {form} and {keys_case}");
                let (status, body) = emulator.post(&line, &request).await;
                assert_eq!(
                    status,
                    refusal.status(),
                    "case {case:?}: expected {}, got {status} with {body}",
                    refusal.status()
                );
                assert_eq!(
                    error_code(&body),
                    refusal.code(),
                    "case {case:?}: got {body}"
                );
                let stated = message(&body);
                let expected = refusal.message(&value);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing above tagged the rule that exists: every call was refused.
    let described = emulator
        .ok("seed", "/describeNotificationRule", &json!({ "Arn": seeded }))
        .await;
    assert!(
        described
            .get("Tags")
            .and_then(Value::as_object)
            .is_some_and(serde_json::Map::is_empty),
        "a refused tagging must not have tagged the rule, got {described}"
    );
}

/// Every operation of this service whose handler MUTATES a stored notification rule —
/// the whole set that has to resolve the rule region-scoped before it writes.
///
/// `DeleteTarget` is the one write of the crate that is deliberately NOT in this set: it
/// drops an address's associations with every notification rule of the ACCOUNT, so it
/// resolves each rule through the unscoped accessor `state.rs` declares for it. Every
/// other write — the destructive one included — addresses ONE rule through the endpoint
/// of the region that holds it.
const WRITE_PATHS: &[&str] = &[
    "Subscribe",
    "UpdateNotificationRule",
    "TagResource",
    "UntagResource",
    "Unsubscribe",
    "DeleteNotificationRule",
];

/// A well-formed `CreateNotificationRule` body carrying one target and one tag, so every
/// write path below has something of the rule to change. `target` is the row's own
/// address: a target is an ACCOUNT-wide resource keyed by the address alone, so a row
/// that must see what became of its rule's subscription cannot share one with another.
fn targeted_create_body(name: &str, target: &str) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": [{ "TargetType": "SNS", "TargetAddress": target }],
        "Tags": { "team": "dev" },
    })
}

/// What a write path answers the endpoint that does NOT hold the rule it names, and what
/// the write leaves behind at the endpoint that does.
#[derive(Debug)]
enum WriteOutcome {
    /// The path models an absence answer, so the endpoint that does not hold the rule
    /// states it: a status, a wire code and the whole text. The write the holding
    /// endpoint serves leaves the rule in the store, changed.
    Absence {
        status: u16,
        code: &'static str,
        message: String,
    },
    /// The path models NO not-found error, so the endpoint that does not hold the rule
    /// answers its ordinary success for the ARN it was GIVEN — which is why such a row is
    /// judged by what the call LEFT rather than by what it said — and the write the
    /// holding endpoint serves removes the rule with everything that existed only for it.
    IdempotentRemoval,
}

/// The request `operation` sends against `arn` — its request LINE and body — together
/// with what that operation answers off its rule's region, each text taken from the
/// `state` module that states it rather than from a literal. `target` is the address the
/// rule at `arn` was created with.
fn write_request(operation: &str, arn: &str, target: &str) -> (String, Value, WriteOutcome) {
    let id = codestar::state::rule_id_of_arn(arn);
    let absence = |status, code, message| WriteOutcome::Absence {
        status,
        code,
        message,
    };
    match operation {
        "Subscribe" => (
            "/subscribe".to_string(),
            json!({
                "Arn": arn,
                // A second address, so the row adds a subscription rather than restating
                // the one the rule already holds.
                "Target": { "TargetType": "SNS", "TargetAddress": format!("{target}-two") },
            }),
            // This path names the missing rule by the whole ARN it was given.
            absence(
                404,
                "ResourceNotFoundException",
                codestar::state::no_rule_with_identifier(arn),
            ),
        ),
        "UpdateNotificationRule" => (
            "/updateNotificationRule".to_string(),
            json!({ "Arn": arn, "Status": "DISABLED" }),
            // This one names it by the id its ARN carries.
            absence(
                404,
                "ResourceNotFoundException",
                codestar::state::no_rule_with_identifier(id),
            ),
        ),
        "TagResource" => (
            "/tagResource".to_string(),
            json!({ "Arn": arn, "Tags": { "env": "prod" } }),
            absence(
                404,
                "ResourceNotFoundException",
                codestar::state::no_resource_with_arn(arn),
            ),
        ),
        "UntagResource" => (
            untag_path(arn, &["team"]),
            json!({}),
            absence(
                404,
                "ResourceNotFoundException",
                codestar::state::no_resource_with_arn(arn),
            ),
        ),
        // Models no not-found error, so it states the same absence in the one client
        // error it does model.
        "Unsubscribe" => (
            "/unsubscribe".to_string(),
            json!({ "Arn": arn, "TargetAddress": target }),
            absence(
                400,
                "ValidationException",
                codestar::state::no_rule_with_identifier(id),
            ),
        ),
        // The destructive write, and the only one with no absence answer of any kind:
        // `Unsubscribe` models no not-found error either but still states the absence in
        // the error it does model, while this one answers for the ARN it was given whether
        // or not the endpoint holds a rule under it — so here only the store says whether
        // the region guard held.
        "DeleteNotificationRule" => (
            "/deleteNotificationRule".to_string(),
            json!({ "Arn": arn }),
            WriteOutcome::IdempotentRemoval,
        ),
        other => panic!("no write request is defined for {other:?}"),
    }
}

/// Everything `region`'s endpoint reports about the rule at `arn`, as one value a case can
/// compare before and after a call.
async fn described_in(emulator: &Emulator, case: &str, region: &str, arn: &str) -> Value {
    let (status, described) = emulator
        .post_in(region, "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the region that holds the rule describes it, got {status} with {described}"
    );
    described
}

/// RULE: a handler that MUTATES a stored notification rule resolves it through the
/// region-scoped lookup — a rule is addressed through the endpoint of the region that
/// holds it — so every write path serves only that endpoint: another region answers that
/// operation's own answer for a rule it does not hold and leaves the rule, its name claim
/// and its target subscriptions exactly as they were.
///
/// The rows are every write path of the service — the two that used to resolve the rule a
/// second time through the unscoped map among them, and the destructive one, which models
/// no not-found error and so answers the same success off its rule's region as on it —
/// crossed with two (holding region, asking region) pairs, so neither the answer nor the
/// write can be keyed to one operation or one region.
#[tokio::test]
async fn a_stored_rule_is_written_only_through_the_region_that_holds_it() {
    let emulator = Emulator::new();

    for (pair, home, other) in [
        (
            "held in us-east-1, asked in eu-west-1",
            "us-east-1",
            "eu-west-1",
        ),
        (
            "held in ap-south-1, asked in us-west-2",
            "ap-south-1",
            "us-west-2",
        ),
    ] {
        for operation in WRITE_PATHS {
            let case = format!("{operation}, {pair}");
            // One rule per row, created through the endpoint that is to hold it. The name
            // carries the row because a rule name is taken for the whole account, and the
            // address does because a target is an account-wide resource.
            let name = format!("regional-write-{home}-{}", operation.to_lowercase());
            let target = format!("{TARGET}-{home}-{}", operation.to_lowercase());
            let (status, created) = emulator
                .post_in(
                    home,
                    "/createNotificationRule",
                    &targeted_create_body(&name, &target),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the create must succeed, got {status} with {created}"
            );
            let arn = string(&created, "Arn");
            let before = described_in(&emulator, &case, home, &arn).await;

            // The endpoint that does not hold the rule answers what this operation answers
            // for a rule it does not hold — its own absence answer where it models one,
            // and otherwise the success it owes the ARN it was given — but never the
            // refusal a malformed ARN gets, and never a success that reports a write.
            let (line, body, outcome) = write_request(operation, &arn, &target);
            let (status, answered) = emulator.post_in(other, &line, &body).await;
            match &outcome {
                WriteOutcome::Absence {
                    status: absent_status,
                    code,
                    message: absent_message,
                } => {
                    assert_eq!(
                        status, *absent_status,
                        "case {case:?}: expected {absent_status}, got {status} with {answered}"
                    );
                    assert_eq!(error_code(&answered), *code, "case {case:?}: got {answered}");
                    let stated = message(&answered);
                    assert_eq!(
                        stated, *absent_message,
                        "case {case:?}: expected {absent_message:?}, got {stated:?}"
                    );
                }
                WriteOutcome::IdempotentRemoval => {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: a path modelling no not-found error answers the ARN it \
                         was given, got {status} with {answered}"
                    );
                    assert_eq!(
                        string(&answered, "Arn"),
                        arn,
                        "case {case:?}: it answers for the ARN it was given, got {answered}"
                    );
                }
            }

            // And it wrote nothing: the rule the other region holds is unchanged, down to
            // the instant it reports as the one it was most recently updated at, its name
            // is still the account's claim on it, and its target still holds the
            // subscription that only this rule has.
            let untouched = described_in(&emulator, &case, home, &arn).await;
            assert_eq!(
                untouched, before,
                "case {case:?}: a write off the rule's region must change nothing, expected \
                 {before}, got {untouched}"
            );
            let (status, retaken) = emulator
                .post_in(
                    other,
                    "/createNotificationRule",
                    &targeted_create_body(&name, &target),
                )
                .await;
            assert_eq!(
                status, 409,
                "case {case:?}: the rule must still hold its name, got {status} with {retaken}"
            );
            assert_eq!(
                message(&retaken),
                codestar::state::RULE_NAME_ALREADY_IN_USE,
                "case {case:?}: got {retaken}"
            );
            let targets = listed_addresses(&emulator, &case, home).await;
            assert!(
                targets.contains(&target),
                "case {case:?}: the rule's target must still be registered, got {targets:?}"
            );

            // The region that DOES hold the rule serves the very same request, and the
            // write it performs is what the next read reports.
            let (status, served) = emulator.post_in(home, &line, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the holding region serves the write, got {status} with {served}"
            );
            match &outcome {
                WriteOutcome::Absence { .. } => {
                    let written = described_in(&emulator, &case, home, &arn).await;
                    assert_ne!(
                        written, before,
                        "case {case:?}: the served write must have changed the rule, got {written}"
                    );
                }
                WriteOutcome::IdempotentRemoval => {
                    // Everything that existed only for the rule went with it: it no longer
                    // describes, its target is no longer a target of the account, and its
                    // name is the account's to take again.
                    let (status, gone) = emulator
                        .post_in(home, "/describeNotificationRule", &json!({ "Arn": arn }))
                        .await;
                    assert_eq!(
                        status, 404,
                        "case {case:?}: the served delete must have removed the rule, got \
                         {status} with {gone}"
                    );
                    assert_eq!(
                        error_code(&gone),
                        "ResourceNotFoundException",
                        "case {case:?}: got {gone}"
                    );
                    let targets = listed_addresses(&emulator, &case, home).await;
                    assert!(
                        !targets.contains(&target),
                        "case {case:?}: the removed rule's target must be gone, got {targets:?}"
                    );
                    let (status, remade) = emulator
                        .post_in(
                            home,
                            "/createNotificationRule",
                            &targeted_create_body(&name, &target),
                        )
                        .await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: the removed rule's name must be free again, got {status} \
                         with {remade}"
                    );
                }
            }
        }
    }
}

/// The SigV4 credential scopes a create can arrive under, each beside the region the rule
/// it mints must land in: `None` is a request carrying no `Authorization` header at all, and
/// the rows differ in WHERE the character an ARN field cannot carry sits (inside the region,
/// at either end), WHICH character it is (a space, a tab, the ARN field separator), and
/// whether the scope names a region at all. A scope whose region an ARN can carry is served
/// in that region; every other row is served where a request with no scope is.
const CREDENTIAL_SCOPES: &[(&str, Option<&str>, &str)] = &[
    ("a well-formed region", Some("us-east-1"), "us-east-1"),
    (
        "another partition's region",
        Some("us-gov-west-1"),
        "us-gov-west-1",
    ),
    ("a region holding a space", Some("us east 1"), "us-east-1"),
    ("a region opening on a space", Some(" us-east-1"), "us-east-1"),
    ("a region ending on a space", Some("us-east-1 "), "us-east-1"),
    ("a region holding a tab", Some("us\teast-1"), "us-east-1"),
    (
        "a region holding the ARN field separator",
        Some("us:east:1"),
        "us-east-1",
    ),
    ("an empty region", Some(""), "us-east-1"),
    ("no credential scope at all", None, "us-east-1"),
];

/// The region field of a notification-rule ARN.
fn arn_region(arn: &str) -> &str {
    arn.split(':').nth(3).unwrap_or_default()
}

/// RULE: a notification rule is only ever minted under an ARN of the very modelled form
/// the service requires of an ARN a caller submits — so whatever region a request's
/// credential scope names, the rule it creates is reachable by every operation that
/// addresses a rule by ARN, and deleting it gives its name back to the account.
///
/// The rows are every form of credential scope a create can arrive under, including the
/// ones whose region no ARN field can carry: those are served in the region a scopeless
/// request is served in rather than minting an identifier the service would then refuse.
#[tokio::test]
async fn a_rule_is_minted_under_an_arn_this_service_addresses_whatever_region_is_signed_for() {
    let emulator = Emulator::new();

    for (index, (case, scope, expected_region)) in CREDENTIAL_SCOPES.iter().enumerate() {
        // A rule name is taken for the whole account, so each row brings its own.
        let name = format!("scoped-create-{index}");

        let (status, created) = emulator
            .post_scoped(*scope, "/createNotificationRule", &create_body(&name))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must succeed, got {status} with {created}"
        );
        let arn = string(&created, "Arn");

        // The minted ARN carries the region the request is served in, and the calls below
        // — a describe, an update and a delete that are all SERVED — are what show it
        // satisfies the expression a submitted ARN is judged against.
        let expected_region = *expected_region;
        assert_eq!(
            arn_region(&arn),
            expected_region,
            "case {case:?}: expected the rule to be minted in {expected_region:?}, got {arn:?}"
        );

        // It reads back through the endpoint that minted it, and the region-keyed listing
        // names it.
        let (status, described) = emulator
            .post_scoped(*scope, "/describeNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the rule must describe, got {status} with {described}"
        );
        assert_eq!(
            string(&described, "Name"),
            name,
            "case {case:?}: expected the created rule, got {described}"
        );
        let (status, listed) = emulator
            .post_scoped(*scope, "/listNotificationRules", &json!({}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the listing must be served, got {status} with {listed}"
        );
        assert!(
            listed
                .get("NotificationRules")
                .and_then(Value::as_array)
                .is_some_and(|rules| rules
                    .iter()
                    .any(|rule| string(rule, "Arn") == arn)),
            "case {case:?}: the region that holds the rule must list it, got {listed}"
        );

        // And it is writable and removable: a write path serves it, and the delete gives
        // the name back to the account, so the same name is free for a later create.
        let (status, updated) = emulator
            .post_scoped(
                *scope,
                "/updateNotificationRule",
                &json!({ "Arn": arn, "Status": "DISABLED" }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update must be served, got {status} with {updated}"
        );
        let (status, deleted) = emulator
            .post_scoped(*scope, "/deleteNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the delete must be served, got {status} with {deleted}"
        );
        assert_eq!(
            string(&deleted, "Arn"),
            arn,
            "case {case:?}: the delete answers for the ARN it was given, got {deleted}"
        );

        let (status, recreated) = emulator
            .post("/createNotificationRule", &create_body(&name))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the deleted rule's name must be free again, got {status} with \
             {recreated}"
        );
        let (status, cleaned) = emulator
            .post(
                "/deleteNotificationRule",
                &json!({ "Arn": string(&recreated, "Arn") }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the replacement rule is removed again, got {status} with {cleaned}"
        );
    }
}
