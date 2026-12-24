// SPDX-License-Identifier: CC0-1.0

//! The BUDGET a parameter's ARN has, end to end over the awsJson1_1 wire.
//!
//! RULE under test: **a Parameter Store call is authorized against the ARN of the parameter
//! (or hierarchy) its `Name` addresses, and that ARN is only an ARN at all up to 1011
//! characters — "the reported maximum length of 2048 characters for a parameter name includes
//! 1037 characters that are reserved for internal use by Systems Manager. The maximum length
//! for a parameter name that you specify is 1011 characters. This count of 1011 characters
//! includes the characters in the ARN that precede the name you specify"
//! (`smithy_query(query="doc",shape="PutParameterRequest",member="Name")`) — so a name whose
//! ARN is past that budget names a resource no statement could cover, and every call
//! addressing it is refused `AccessDeniedException` (HTTP 400) naming the principal, the
//! action and the ARN built from the name the request carried, while a name whose ARN fits is
//! served.** The decision comes before anything is read or written, so a refused write leaves
//! the store exactly as it was.
//!
//! Why it matters beyond the refusal: the modelled `PSParameterName` admits twice the budget,
//! so an emulator that serves such a name mints a parameter AWS can never address — every
//! later read of it disagrees with AWS in the other direction, and a client that handles the
//! denial (a shorter name, a different hierarchy) is never exercised.
//!
//! The rows differ along what the rule generalises over: how far the derived ARN sits from the
//! published budget (one character short of it, exactly at it, one past it — the shortest name
//! the rule refuses — and far past it), and WHICH call addresses the name (the write, the four
//! reads, the two deletes, the two label calls and the hierarchy read, which is decided about
//! the PATH's own ARN). Every case goes through the front door a client uses — the shared
//! harness in `all/parameter_store.rs` dispatches `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` through the multi-service router — so nothing reaches
//! into the state struct and the served rows are read back through `GetParameter`.

use serde_json::{json, Value};

use crate::parameter_store::{call, error_code, error_message, router, ACCOUNT, REGION};

/// The greatest number of characters a parameter's fully qualified name may have, the ARN
/// prefix that precedes it included — written out here rather than read from the crate, so the
/// published figure itself is what the assertions are about (`PutParameter`'s `Name` doc,
/// quoted in the module docs).
const ARN_BUDGET: usize = 1011;

/// The characters of the ARN that precede the name, which count toward [`ARN_BUDGET`]: "the
/// following 45 characters count toward the 1011 character maximum for a parameter created in
/// the US East (Ohio) Region: `arn:aws:ssm:us-east-2:111122223333:parameter/`" (the same doc).
/// This endpoint's Region and account are the same width, so the prefix is that long here too.
fn arn_prefix() -> String {
    format!("arn:aws:ssm:{REGION}:{ACCOUNT}:parameter/")
}

/// A parameter name whose derived ARN is exactly `arn_length` characters long: the leading
/// separator a fully qualified name carries, then as many name characters as the budget
/// leaves. The characters are ones the name grammar admits (`a-zA-Z0-9_.-`) and the name lies
/// in no hierarchy, so nothing but its LENGTH is in question.
fn name_of_arn_length(arn_length: usize) -> String {
    let prefix = arn_prefix().chars().count();
    assert!(
        arn_length > prefix,
        "an ARN of {arn_length} characters is shorter than the {prefix}-character prefix"
    );
    format!("/{}", "a".repeat(arn_length - prefix))
}

/// The ARN the service builds from `name`, which is the resource a refusal names.
fn parameter_arn(name: &str) -> String {
    format!("{}{}", arn_prefix(), name.trim_start_matches('/'))
}

/// The principal every call of this suite is signed as: the account's own published
/// credential, which is the caller no identity-based document bounds — so a refusal here is
/// about the RESOURCE and nothing else.
fn principal() -> String {
    service_common::caller_principal::ambient_user_arn()
}

/// IAM's sentence for a call no statement could cover, with no rule clause after it: there is
/// no resource for a rule to be written about.
fn not_authorized(operation: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: ssm:{operation} on resource: {resource}",
        principal()
    )
}

/// One call under test: the operation, and the body it takes for the name under test.
struct Call {
    /// The operation name, as `X-Amz-Target` spells it.
    operation: &'static str,
    /// The request body, built from the name the row is about.
    body: fn(&str) -> Value,
}

/// Every call that addresses ONE parameter (or hierarchy) by name: the write, the three named
/// reads, the batch read, the two deletes, the two label calls, and the hierarchy read whose
/// `Path` is the name it is decided about.
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: "PutParameter",
            body: |name| json!({ "Name": name, "Value": "held", "Type": "String" }),
        },
        Call {
            operation: "GetParameter",
            body: |name| json!({ "Name": name }),
        },
        Call {
            operation: "GetParameters",
            body: |name| json!({ "Names": [name] }),
        },
        Call {
            operation: "GetParameterHistory",
            body: |name| json!({ "Name": name }),
        },
        Call {
            operation: "DeleteParameter",
            body: |name| json!({ "Name": name }),
        },
        Call {
            operation: "DeleteParameters",
            body: |name| json!({ "Names": [name] }),
        },
        Call {
            operation: "LabelParameterVersion",
            body: |name| json!({ "Name": name, "Labels": ["probe"] }),
        },
        Call {
            operation: "UnlabelParameterVersion",
            body: |name| {
                json!({ "Name": name, "ParameterVersion": 1, "Labels": ["probe"] })
            },
        },
        Call {
            operation: "GetParametersByPath",
            body: |name| json!({ "Path": name, "Recursive": true }),
        },
    ]
}

/// RULE: every call addressing a name whose ARN is past the budget is denied, naming the
/// principal, its own action and the ARN built from that name — and the store is left with
/// nothing under it.
#[tokio::test]
async fn a_name_past_the_arn_budget_is_denied_by_every_call_that_addresses_it() {
    let router = router();

    // One row per distance past the published budget: the shortest name the rule refuses, and
    // names far past it — the second of which is still inside the modelled `PSParameterName`
    // length of 2048, so the boundary walk admits it and this rule is what refuses it.
    for arn_length in [ARN_BUDGET + 1, ARN_BUDGET + 100, 2 * ARN_BUDGET] {
        let name = name_of_arn_length(arn_length);
        let resource = parameter_arn(&name);
        for Call { operation, body } in calls() {
            let case = format!("{operation} with an ARN of {arn_length} characters");
            let case = case.as_str();
            let (status, response) = call(&router, operation, &body(&name)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the denial at 400, got {status} with {response}"
            );
            assert_eq!(
                error_code(&response),
                "AccessDeniedException",
                "case {case:?}: expected AccessDeniedException, got {response}"
            );
            let expected = not_authorized(operation, &resource);
            assert_eq!(
                error_message(&response),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&response)
            );
        }
    }
}

/// RULE, at the other side of the bound: a name whose ARN fits the budget is served — the
/// write mints the parameter and the read answers the value it stored, at the budget itself
/// and one character short of it.
#[tokio::test]
async fn a_name_within_the_arn_budget_is_served_and_reads_back() {
    let router = router();

    for arn_length in [ARN_BUDGET - 1, ARN_BUDGET] {
        let name = name_of_arn_length(arn_length);
        let case = format!("an ARN of {arn_length} characters");
        let case = case.as_str();
        let value = format!("held-at-{arn_length}");
        let (status, written) = call(
            &router,
            "PutParameter",
            &json!({ "Name": name, "Value": value, "Type": "String" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the write to be served, got {status} with {written}"
        );
        assert_eq!(
            written["Version"].as_i64(),
            Some(1),
            "case {case:?}: expected the first version, got {written}"
        );

        let (status, read) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to be served, got {status} with {read}"
        );
        assert_eq!(
            read["Parameter"]["Value"].as_str(),
            Some(value.as_str()),
            "case {case:?}: expected the value the write stored, got {read}"
        );
        assert_eq!(
            read["Parameter"]["ARN"].as_str(),
            Some(parameter_arn(&name).as_str()),
            "case {case:?}: expected the ARN the name derives, got {read}"
        );
        assert_eq!(
            read["Parameter"]["ARN"].as_str().map(str::len),
            Some(arn_length),
            "case {case:?}: expected an ARN of exactly {arn_length} characters, got {read}"
        );
    }
}
