// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause of this service QUOTES, end to end over the awsQuery wire.
//!
//! The rule under test: a constraint message is built from the request — `1 validation error
//! detected: Value '<value>' at '<member>' failed to satisfy constraint: <requirement>` — so the
//! value it echoes is the value the caller SENT. A member whose own declared maximum is above
//! the flat per-clause ceiling the shared validating walk keeps (256 bytes, sized for the
//! members most models declare) can only ever break that maximum with a value longer than the
//! ceiling, so its clause quotes the submitted value WHOLE rather than a prefix nobody
//! submitted.
//!
//! The rows span that class of member rather than one of them: a template submitted by
//! reference, a stack policy submitted by reference and by value, an extension's package
//! location and a type policy document — on each operation that takes one — each a different
//! declared maximum, and each at a different distance past it. Beside them, the other half:
//! a value AT the maximum earns no length clause at all, and a member declared under the shared
//! ceiling keeps the answer it had.

use crate::harness::{call, member, refusal, router};

/// A value whose length one clause is about, and the clause it earns.
struct Quoted {
    case: &'static str,
    /// The operation the member is submitted to.
    action: &'static str,
    /// The member as the API spells it, which is how the request names it.
    member: &'static str,
    /// The member as the validating walk spells it in a clause, which is the API's spelling
    /// with its first character lowercased.
    path: &'static str,
    /// The maximum the model declares for the member, which the clause states as the
    /// requirement.
    maximum: usize,
    /// How far past that maximum the submitted value is.
    past: usize,
    /// Whatever else the request has to carry for this to be the only clause: every member the
    /// operation requires, well formed.
    beside: Vec<(String, String)>,
}

/// A template body every row that needs one carries: well formed, so nothing but the member
/// under test is refused.
const TEMPLATE: &str = r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#;

/// An extension type name the model's own pattern admits
/// (`^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}(::MODULE){0,1}$`).
const TYPE_NAME: &str = "MyOrg::MyService::MyResource";

/// Each member a caller SIZES, on each operation that takes it, with the maximum the model
/// declares for it.
///
/// Source for every maximum: the model itself —
/// `smithy_query(query="operation", operation="CreateStack")` gives `TemplateURL`
/// `@length(1..5120)`, `StackPolicyURL` `@length(1..5120)` and `StackPolicyBody`
/// `@length(1..16384)`; `operation="UpdateStack"` gives `StackPolicyDuringUpdateURL`
/// `@length(1..5120)`; `operation="RegisterType"` gives `SchemaHandlerPackage`
/// `@length(1..4096)`; `operation="PutTypePolicy"` gives `PolicyDocument` `@length(1..8192)`.
fn rows() -> Vec<Quoted> {
    vec![
        Quoted {
            case: "a stack policy submitted by reference, one byte past its maximum",
            action: "CreateStack",
            member: "StackPolicyURL",
            path: "stackPolicyURL",
            maximum: 5120,
            past: 1,
            beside: vec![
                member("StackName", "policy-url-stack"),
                member("TemplateBody", TEMPLATE),
            ],
        },
        Quoted {
            case: "a stack policy submitted by reference, far past its maximum",
            action: "SetStackPolicy",
            member: "StackPolicyURL",
            path: "stackPolicyURL",
            maximum: 5120,
            past: 2_000,
            beside: vec![member("StackName", "policy-url-stack")],
        },
        Quoted {
            case: "the stack policy an update deploys under, past its maximum",
            action: "UpdateStack",
            member: "StackPolicyDuringUpdateURL",
            path: "stackPolicyDuringUpdateURL",
            maximum: 5120,
            past: 37,
            beside: vec![
                member("StackName", "policy-url-stack"),
                member("TemplateBody", TEMPLATE),
            ],
        },
        Quoted {
            case: "a stack policy submitted by value, past its maximum",
            action: "CreateStack",
            member: "StackPolicyBody",
            path: "stackPolicyBody",
            maximum: 16_384,
            past: 1,
            beside: vec![
                member("StackName", "policy-body-stack"),
                member("TemplateBody", TEMPLATE),
            ],
        },
        Quoted {
            case: "a template submitted by reference, past its maximum",
            action: "CreateChangeSet",
            member: "TemplateURL",
            path: "templateURL",
            maximum: 5120,
            past: 400,
            beside: vec![
                member("StackName", "template-url-stack"),
                member("ChangeSetName", "a-change-set"),
            ],
        },
        Quoted {
            case: "an extension's package location, past its maximum",
            action: "RegisterType",
            member: "SchemaHandlerPackage",
            path: "schemaHandlerPackage",
            maximum: 4_096,
            past: 11,
            beside: vec![member("TypeName", TYPE_NAME)],
        },
        Quoted {
            case: "a type policy document, past its maximum",
            action: "PutTypePolicy",
            member: "PolicyDocument",
            path: "policyDocument",
            maximum: 8_192,
            past: 64,
            beside: vec![
                member("Type", "RESOURCE"),
                member("TypeName", TYPE_NAME),
            ],
        },
    ]
}

/// A value of exactly `length` bytes that reads as the kind of value the member holds: an S3
/// location padded in its query for a member that takes one, a padded document otherwise.
fn sized(member_name: &str, length: usize) -> String {
    let prefix = if member_name.ends_with("URL") || member_name.ends_with("Package") {
        "https://s3.amazonaws.com/a-bucket/object.json?pad="
    } else {
        r#"{"Statement":"#
    };
    format!("{prefix}{}", "p".repeat(length - prefix.len()))
}

/// RULE: a clause about a member whose declared maximum is above the shared per-clause ceiling
/// quotes the value the request sent WHOLE, naming the member and the maximum the model
/// declares for it.
#[tokio::test]
async fn a_value_past_a_long_maximum_is_quoted_whole() {
    let router = router();
    for row in rows() {
        let value = sized(row.member, row.maximum + row.past);
        let mut members = row.beside.clone();
        members.push(member(row.member, &value));
        let (status, body) = call(&router, row.action, &members).await;
        let (code, message) = refusal(&body);
        let expected = format!(
            "1 validation error detected: Value '{value}' at '{}' failed to satisfy constraint: \
             Member must have length less than or equal to {}",
            row.path, row.maximum
        );
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationError", expected.as_str()),
            "case {:?}: expected the clause quoting the {}-byte value whole, got {status} \
             {code:?} a {}-byte message",
            row.case,
            value.len(),
            message.len()
        );
    }
}

/// RULE: the maximum itself is the bound — a value AT it breaks no length constraint, so no
/// clause about its length is answered, whatever else the operation then makes of the value.
#[tokio::test]
async fn a_value_at_a_long_maximum_earns_no_length_clause() {
    let router = router();
    for row in rows() {
        let value = sized(row.member, row.maximum);
        let mut members = row.beside.clone();
        members.push(member(row.member, &value));
        let (_, body) = call(&router, row.action, &members).await;
        let (_, message) = refusal(&body);
        let clause = format!("Member must have length less than or equal to {}", row.maximum);
        assert!(
            !message.contains(&clause),
            "case {:?}: a {}-byte value is within the bound, got {message:?}",
            row.case,
            value.len()
        );
    }
}

/// RULE: a member the model declares no longer than the shared ceiling keeps the answer it had —
/// its whole value fits that ceiling, so there is nothing for this service to state differently.
#[tokio::test]
async fn a_short_member_keeps_the_shared_clause() {
    let router = router();
    // `CreateStackInput$ClientRequestToken` targets `ClientRequestToken`, `@length(1..128)`
    // with `@pattern(^[a-zA-Z0-9][-a-zA-Z0-9]*$)`
    // (`smithy_query(query="operation", operation="CreateStack")`).
    let token = format!("t{}", "o".repeat(128));
    let (status, body) = call(
        &router,
        "CreateStack",
        &[
            member("StackName", "short-member-stack"),
            member("TemplateBody", TEMPLATE),
            member("ClientRequestToken", &token),
        ],
    )
    .await;
    let (code, message) = refusal(&body);
    let expected = format!(
        "1 validation error detected: Value '{token}' at 'clientRequestToken' failed to satisfy \
         constraint: Member must have length less than or equal to 128"
    );
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, "ValidationError", expected.as_str()),
        "case \"a token one byte past its maximum\": expected {expected:?}, got {status} \
         {code:?} {message:?}"
    );
}
