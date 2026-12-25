// SPDX-License-Identifier: CC0-1.0

//! What this service answers for a value a member's modelled `@pattern` does not admit, where
//! the framework's own constraint walk never applied that expression — and where the walk
//! applies a constraint this service states at another position.
//!
//! RULE: a member's `@pattern` is a requirement about the REQUEST. A value the expression does
//! not admit is refused HTTP 400 `ValidationException` with this service's
//! single-validation-error sentence, naming the member the walk reports and quoting the
//! expression the WHOLE value had to satisfy — before any state this service holds is read, so
//! before a store lookup, a uniqueness check or anything else a handler does.
//!
//! The expressions this covers are the two the framework's walk declares and does not apply:
//!
//! * one it cannot COMPILE — `ArnOrName`'s closing negative look-behind `(?<!-)`
//!   (`smithy_query(query="shape",shape="ArnOrName")`), which keeps a trailing hyphen out of a
//!   resource name and which the walk's engine has no construct for;
//! * one it SEARCHES where AWS measures the WHOLE value — the open expression `.*`
//!   (`smithy_query(query="shape",shape="HubDescription")`), whose `.` matches no LINE
//!   TERMINATOR, so a value carrying one is outside it however much of the value matched.
//!
//! The rows span what each rule generalises over: which member carries the expression and which
//! operation reads it, WHICH part of the expression a value breaks (the look-behind, the
//! character class, the counted length of the name), where the offending character sits, and —
//! for the open expression — each line terminator the grammar names and its placement.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`], so what these tests exercise is what a real SDK
//! client gets.

use serde_json::json;

use crate::inference_deployment_lifecycle::{error_code, message, Emulator};

/// The expression `ArnOrName` declares, written out here rather than read from the
/// implementation so the sentence is pinned to the MODEL.
///
/// Source, character for character:
/// `smithy_query(query="shape",shape="ArnOrName")`.
const ARN_OR_NAME_PATTERN: &str = r"^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:[a-z\-]*\/)?([a-zA-Z0-9]([a-zA-Z0-9-]){0,62})(?<!-)$";

/// The open expression this model gives a member it publishes no grammar for.
///
/// Source: `smithy_query(query="shape",shape="HubDescription")`.
const OPEN_PATTERN: &str = ".*";

/// The expression `CapacityReservationFilterValue` declares — the element shape of the
/// `Values` list a `CapacityReservationFilter` carries.
///
/// Source: `smithy_query(query="shape",shape="CapacityReservationFilterValue")`.
const FILTER_VALUE_PATTERN: &str = "^(Scheduled|Active|Expired)$";

/// The clause this service states for a value outside a member's expression: the value as the
/// request sent it, the member path the walk reports, and the expression the WHOLE value had to
/// satisfy (an anchored expression quoted without the anchors that made the match total).
fn pattern_clause(value: &str, member: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {expression}"
    )
}

/// `ArnOrName`'s expression as a refusal quotes it: the whole-value expression, which is the
/// model's text without the `^`/`$` pair that made its match total.
fn arn_or_name_expression() -> String {
    ARN_OR_NAME_PATTERN
        .trim_start_matches('^')
        .trim_end_matches('$')
        .to_string()
}

/// RULE: a value a name-or-ARN member carries that `ArnOrName` does not admit is refused as
/// malformed input, naming that member — never resolved into an ARN and reported as a resource
/// the account does not hold.
#[tokio::test]
async fn a_name_outside_its_expression_is_refused_before_the_lookup() {
    let emulator = Emulator::new();
    // A name of exactly the 63 characters the expression's counted class admits, and one
    // character past it.
    let at_the_bound = format!("a{}", "b".repeat(62));
    let past_the_bound = format!("a{}", "b".repeat(63));
    // (case, operation, member, the value sent, whether the expression refuses it)
    let rows: Vec<(&str, &str, &str, String, bool)> = vec![
        (
            "an algorithm name ending in the hyphen the look-behind excludes",
            "DescribeAlgorithm",
            "AlgorithmName",
            "scorer-".to_string(),
            true,
        ),
        (
            "a group name ending in that hyphen",
            "DescribeModelPackageGroup",
            "ModelPackageGroupName",
            "catalog-".to_string(),
            true,
        ),
        (
            "a group name ending in that hyphen, at a delete",
            "DeleteModelPackageGroup",
            "ModelPackageGroupName",
            "catalog-".to_string(),
            true,
        ),
        (
            "a name carrying a character outside the class",
            "DescribeModelPackageGroup",
            "ModelPackageGroupName",
            "catalog_x".to_string(),
            true,
        ),
        (
            "a name opening with the hyphen the class admits only after the first character",
            "DescribeAlgorithm",
            "AlgorithmName",
            "-scorer".to_string(),
            true,
        ),
        (
            "a name one character past the counted class",
            "DescribeAlgorithm",
            "AlgorithmName",
            past_the_bound.clone(),
            true,
        ),
        (
            "a name at the counted class's bound",
            "DescribeAlgorithm",
            "AlgorithmName",
            at_the_bound.clone(),
            false,
        ),
        (
            "a name carrying an inner hyphen, which the class admits",
            "DescribeAlgorithm",
            "AlgorithmName",
            "scorer-one".to_string(),
            false,
        ),
        (
            "a bare name the expression admits",
            "DescribeModelPackageGroup",
            "ModelPackageGroupName",
            "catalog".to_string(),
            false,
        ),
    ];

    for (case, operation, member, value, refused) in rows {
        let (status, body) = emulator.call(operation, &json!({ member: value })).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
        // The member path a clause states it at is the walk's own: the input member, lowerCamel.
        let reported = format!(
            "{}{}",
            member[..1].to_lowercase(),
            &member[1..]
        );
        if refused {
            assert_eq!(
                message(&body),
                pattern_clause(&value, &reported, &arn_or_name_expression()),
                "case {case:?}: a value outside the member's expression must be refused as \
                 malformed input"
            );
        } else {
            assert!(
                !message(&body).starts_with("1 validation error detected: "),
                "case {case:?}: a value the expression admits must reach the lookup, got {:?}",
                message(&body)
            );
        }
    }
}

/// RULE: the expression is a requirement about the request, so it is answered BEFORE the state
/// a handler reads — including before the uniqueness check a create makes, so a create that
/// breaks both is told about its malformed input rather than about the name it reused.
#[tokio::test]
async fn an_open_expression_is_answered_before_the_conflict_check() {
    let emulator = Emulator::new();
    let name = "hub-one";
    emulator
        .ok(
            "CreateHub",
            &json!({ "HubName": name, "HubDescription": "the first hub" }),
        )
        .await;

    // Rows differ in which line terminator the description carries and where it sits; the
    // name is the one the account already holds in every row, so each row also pins the
    // ORDER of the two refusals.
    let rows: [(&str, String); 6] = [
        ("a line feed inside", "first line\nsecond line".to_string()),
        ("a carriage return inside", "first\rsecond".to_string()),
        ("a trailing line feed", "a description\n".to_string()),
        ("a leading line feed", "\na description".to_string()),
        ("a line separator", "a\u{2028}description".to_string()),
        ("a paragraph separator", "a\u{2029}description".to_string()),
    ];
    for (case, description) in rows {
        let (status, body) = emulator
            .call(
                "CreateHub",
                &json!({ "HubName": name, "HubDescription": description }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: the malformed description must be answered before the name \
             conflict, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            pattern_clause(&description, "hubDescription", OPEN_PATTERN),
            "case {case:?}: the clause must quote the description as sent, at its own member"
        );
    }

    // The other arm: a description the open expression admits reaches the handler, which is
    // where the name conflict is answered.
    let (status, body) = emulator
        .call(
            "CreateHub",
            &json!({ "HubName": name, "HubDescription": "a second\tdescription" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ResourceInUse"),
        "a description carrying no line terminator must reach the conflict check, got {status} \
         with {body}"
    );
}

/// RULE (the same expression, every member that declares it): the open expression is a
/// requirement about the value END TO END, so a value carrying a line terminator is refused at
/// whichever member declares that expression and whichever operation reads it — before the
/// resource the request names is looked up at all.
#[tokio::test]
async fn the_open_expression_is_one_requirement_on_every_member_that_declares_it() {
    let emulator = Emulator::new();
    // (case, operation, member, the value sent, the member path the clause names)
    let rows: Vec<(&str, &str, &str, String, &str)> = vec![
        (
            "a resource policy written across several lines",
            "PutModelPackageGroupPolicy",
            "ResourcePolicy",
            "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": []\n}".to_string(),
            "resourcePolicy",
        ),
        (
            "a hub content document written across several lines",
            "ImportHubContent",
            "HubContentDocument",
            "{\n  \"Notebook\": \"intro.ipynb\"\n}".to_string(),
            "hubContentDocument",
        ),
        (
            "a hub display name carrying a line terminator",
            "CreateHub",
            "HubDisplayName",
            "two\nlines".to_string(),
            "hubDisplayName",
        ),
    ];
    for (case, operation, member, value, reported) in rows {
        // The resource every row names is one the account does not hold, so a row that
        // reached the handler would be answered with that absence instead.
        let request = match operation {
            "PutModelPackageGroupPolicy" => {
                json!({ "ModelPackageGroupName": "no-such-group", member: value })
            }
            "ImportHubContent" => json!({
                "HubName": "no-such-hub",
                "HubContentName": "content",
                "HubContentType": "Model",
                "DocumentSchemaVersion": "1.0.0",
                member: value,
            }),
            _ => json!({ "HubName": "no-such-hub", "HubDescription": "one line", member: value }),
        };
        let (status, body) = emulator.call(operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            pattern_clause(&value, reported, OPEN_PATTERN),
            "case {case:?}: the clause must quote the value as sent, at the member that \
             declares the expression"
        );
    }
}

/// RULE: a constraint broken by the ELEMENTS of a list is stated once at the LIST MEMBER — at
/// the position the walk reports it, the structures the input nests included — quoting the
/// whole list that member held and nesting the element shape's COMPLETE declared constraint
/// set.
#[tokio::test]
async fn an_element_constraint_of_a_nested_list_is_stated_at_that_list() {
    let emulator = Emulator::new();
    // The element shape's whole declared set, in the order a clause states it: the `@length`
    // maximum, its minimum, the `@pattern` (quoted as the whole-value expression), and that an
    // element be there at all.
    let element_set = format!(
        "[Member must have length less than or equal to 64, Member must have length greater \
         than or equal to 1, Member must satisfy regular expression pattern: {}, Member must \
         not be null]",
        FILTER_VALUE_PATTERN
            .trim_start_matches('^')
            .trim_end_matches('$')
    );
    // (case, the values the one filter carries, the list as the clause quotes it)
    let rows: [(&str, Vec<&str>, &str); 4] = [
        (
            "a value whose case the expression does not admit",
            vec!["active"],
            "[active]",
            ),
        (
            "a value outside the admitted set",
            vec!["Cancelled"],
            "[Cancelled]",
        ),
        (
            "two offending values, which are ONE validation error",
            vec!["active", "expired"],
            "[active, expired]",
        ),
        (
            "an admitted value beside an offending one",
            vec!["Active", "pending"],
            "[Active, pending]",
        ),
    ];
    for (case, values, quoted) in rows {
        let (status, body) = emulator
            .call(
                "ListCapacityReservations",
                &json!({ "Filters": [{ "Name": "Status", "Values": values }] }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            format!(
                "1 validation error detected: Value '{quoted}' at 'filters.1.member.values' \
                 failed to satisfy constraint: Member must satisfy constraint: {element_set}"
            ),
            "case {case:?}: the clause must sit at the list member, quote the list the request \
             sent and nest the element shape's whole set"
        );
    }

    // The other arm: a filter whose values the element shape admits is NOT refused here — it
    // reaches the handler, which for this operation is still the scaffold's 501 (its own stub
    // issue), so what this pins is that the check refuses nothing the element shape admits.
    let (status, body) = emulator
        .call(
            "ListCapacityReservations",
            &json!({ "Filters": [{ "Name": "Status", "Values": ["Active", "Expired"] }] }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (501, "NotImplemented"),
        "a filter the element shape admits must reach the handler rather than the constraint \
         refusal, got {status} with {body}"
    );
}

/// RULE: an operation that resolves a name-or-ARN value by PARSING the ARN maps the
/// resource-TYPE segment onto a resource type first, so a segment that names no resource kind
/// of this service is refused naming that segment — while an ARN that parses and names another
/// KIND is held to the addressed kind's own ARN grammar.
#[tokio::test]
async fn an_arn_whose_resource_type_is_no_kind_is_refused_naming_the_segment() {
    let emulator = Emulator::new();
    let account = crate::inference_deployment_lifecycle::ACCOUNT;
    // (case, the value sent, the refusal it earns)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a resource-type segment that is no kind at all",
            format!("arn:aws:sagemaker:us-east-1:{account}:model-package-group-x/catalog"),
            "Invalid resource type: model-package-group-x".to_string(),
        ),
        (
            "a resource-type segment padded out to the member's length bound",
            format!(
                "arn:aws:sagemaker:us-east-1:{account}:{}/catalog",
                "x".repeat(40)
            ),
            format!("Invalid resource type: {}", "x".repeat(40)),
        ),
        (
            "an ARN of a kind this service holds, which parses and is held to the grammar",
            format!("arn:aws:sagemaker:us-east-1:{account}:pipeline/catalog"),
            pattern_clause(
                &format!("arn:aws:sagemaker:us-east-1:{account}:pipeline/catalog"),
                "modelPackageGroupArn",
                r"^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]{9,16}:[0-9]{12}:model-package-group/[\S]{1,2048}$",
            ),
        ),
    ];
    for (case, value, refusal) in rows {
        let (status, body) = emulator
            .call(
                "DeleteModelPackageGroup",
                &json!({ "ModelPackageGroupName": value }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            refusal,
            "case {case:?}: the refusal must state what stopped the resolution"
        );
    }
}
