// SPDX-License-Identifier: CC0-1.0

//! What a queue `Policy` has to BE to be stored, and the FORM the stored document holds its
//! principals in, driven over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`)
//! through the shared harness in [`super::support`].
//!
//! Two rules, both about the document rather than about any one request:
//!
//! 1. **a `Policy` value is stored only when it is a document in the IAM JSON policy language,
//!    in the resource-based form a queue's own policy takes** — an object, a policy-language
//!    version that exists, at least one statement, and in each statement an effect of the two
//!    the language defines, an action by `Action` or `NotAction`, and a principal by
//!    `Principal` or `NotPrincipal`, since a resource-based document states WHO it grants to,
//!    each principal written in one of the forms the language defines for its type (the
//!    untyped shorthand stands for the wildcard alone; a typed map is keyed by `AWS`,
//!    `Service`, `Federated` or `CanonicalUser`, each with its own form).
//!    A value breaking any of those clauses is refused `InvalidAttributeValue` at HTTP 400
//!    naming the attribute, and the policy in force is left exactly as it was — on the write
//!    and on the create alike, since both upload the same attribute.
//! 2. **the stored document holds each statement's principal element in the form a policy
//!    member states its values in**: a list naming ONE principal is held as that principal
//!    alone, and a list naming several stays a list, so a read of the attribute reports the
//!    canonical document rather than the caller's literal bytes.
//!
//! The tables span what the rules generalise over: for the form, WHICH clause of the grammar
//! the value breaks (and the well-formed documents that must still be served, version omitted
//! or legacy, statement written as an object, the whole-element principal wildcard, a
//! principal of each type the language defines); for the principal form, the element
//! (`Principal`, `NotPrincipal`), the principal TYPE under it, the number of entries (one, one
//! repeated, several) and the spelling each entry is written in.

use serde_json::{json, Value};

use super::support::{
    account, all_attributes, call, call_in_query_mode, create, create_ok, emulator, error_code,
    expected_arn, message_of, ok, OTHER_ACCOUNT, QUERY_ERROR_HEADER,
};

/// The sentence Amazon SQS refuses an unacceptable attribute VALUE in, spelled out here rather
/// than read off the implementation: it names the attribute and states nothing else.
fn invalid_policy_message() -> String {
    "Invalid value for the parameter Policy.".to_string()
}

/// The class a refused attribute value draws, and the fault a query-compatible client is told
/// it is: the caller's.
const INVALID_ATTRIBUTE_VALUE: &str = "InvalidAttributeValue";
const SENDER_FAULT: &str = "Sender";

/// The policy-language versions the IAM JSON policy reference documents — the current one and
/// the legacy one. Source: the `Version` element of the IAM JSON policy reference, which
/// documents exactly these two values.
const CURRENT_VERSION: &str = "2012-10-17";
const LEGACY_VERSION: &str = "2008-10-17";

/// A canonical user id, which the Amazon S3 user guide documents as "a 64-character obfuscated
/// identifier": the form the `CanonicalUser` principal type takes.
fn canonical_user_id() -> String {
    "0123456789abcdef".repeat(4)
}

/// A well-formed statement granting the send action to another account's root user on
/// `resource` — the document every row that must be SERVED is built around.
fn grant(resource: &str) -> Value {
    json!({
        "Sid": "served",
        "Effect": "Allow",
        "Principal": {"AWS": format!("arn:aws:iam::{OTHER_ACCOUNT}:root")},
        "Action": "sqs:SendMessage",
        "Resource": resource,
    })
}

/// One row of the document-form table: the value supplied for the attribute and whether a call
/// uploading it is served.
struct FormRow {
    case: &'static str,
    /// The `Policy` value, built for the queue at the ARN handed over.
    policy: fn(&str) -> String,
    /// Whether the document is one Amazon SQS stores.
    served: bool,
}

/// The documents, one row per clause of the grammar plus the well-formed controls.
fn form_rows() -> Vec<FormRow> {
    vec![
        FormRow {
            case: "a document stating the current policy language version",
            policy: |arn| {
                json!({"Version": CURRENT_VERSION, "Statement": [grant(arn)]}).to_string()
            },
            served: true,
        },
        FormRow {
            case: "a document stating the legacy version",
            policy: |arn| {
                json!({"Version": LEGACY_VERSION, "Statement": [grant(arn)]}).to_string()
            },
            served: true,
        },
        FormRow {
            case: "a document stating no version at all, which the language lets it omit",
            policy: |arn| json!({"Statement": [grant(arn)]}).to_string(),
            served: true,
        },
        FormRow {
            case: "one statement written as the object rather than as a list",
            policy: |arn| json!({"Version": CURRENT_VERSION, "Statement": grant(arn)}).to_string(),
            served: true,
        },
        FormRow {
            case: "the whole-element principal wildcard",
            policy: |arn| {
                json!({
                    "Version": CURRENT_VERSION,
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": "sqs:SendMessage",
                        "Resource": arn,
                    }],
                })
                .to_string()
            },
            served: true,
        },
        FormRow {
            case: "a statement naming its principal by NotPrincipal and its action by NotAction",
            policy: |arn| {
                json!({
                    "Version": CURRENT_VERSION,
                    "Statement": [{
                        "Effect": "Deny",
                        "NotPrincipal": {"AWS": format!("arn:aws:iam::{OTHER_ACCOUNT}:root")},
                        // The complements name every principal and every action EXCEPT the
                        // ones written, so the row states them over an action whose denial
                        // would not take the queue's own reads away from the owner.
                        "NotAction": "sqs:GetQueueAttributes",
                        "Resource": arn,
                    }],
                })
                .to_string()
            },
            served: true,
        },
        FormRow {
            case: "a JSON value that is not an object: a list of statements alone",
            policy: |arn| json!([grant(arn)]).to_string(),
            served: false,
        },
        FormRow {
            case: "a JSON value that is not an object: a bare string",
            policy: |_| json!("a policy").to_string(),
            served: false,
        },
        FormRow {
            case: "a version the policy language does not have",
            policy: |arn| json!({"Version": "2019-01-01", "Statement": [grant(arn)]}).to_string(),
            served: false,
        },
        FormRow {
            case: "a document stating no statement at all",
            policy: |_| json!({"Version": CURRENT_VERSION}).to_string(),
            served: false,
        },
        FormRow {
            case: "a statement list holding no statement",
            policy: |_| json!({"Version": CURRENT_VERSION, "Statement": []}).to_string(),
            served: false,
        },
        FormRow {
            case: "a statement that is not an object",
            policy: |_| json!({"Version": CURRENT_VERSION, "Statement": ["served"]}).to_string(),
            served: false,
        },
        FormRow {
            case: "a statement stating no effect",
            policy: |arn| {
                json!({
                    "Version": CURRENT_VERSION,
                    "Statement": [{
                        "Principal": {"AWS": format!("arn:aws:iam::{OTHER_ACCOUNT}:root")},
                        "Action": "sqs:SendMessage",
                        "Resource": arn,
                    }],
                })
                .to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement stating an effect the language does not define",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Effect"] = json!("Permit");
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement stating its effect in another case",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Effect"] = json!("allow");
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement naming no action",
            policy: |arn| {
                json!({
                    "Version": CURRENT_VERSION,
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": format!("arn:aws:iam::{OTHER_ACCOUNT}:root")},
                        "Resource": arn,
                    }],
                })
                .to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement whose action element names nothing",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Action"] = json!([]);
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement naming no principal",
            policy: |arn| {
                json!({
                    "Version": CURRENT_VERSION,
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": "sqs:SendMessage",
                        "Resource": arn,
                    }],
                })
                .to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement whose principal element names no principal type",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement whose principal type names no principal",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({"AWS": []});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a statement whose principal is the empty string",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!("");
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        // The principal TYPES the language defines, each with a value in its own form: the
        // forms are the ones `service_common::iam_policy_principals::names_a_principal`
        // states from the IAM policy reference's "Specifying a principal".
        FormRow {
            case: "an account named by its bare id",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({"AWS": OTHER_ACCOUNT});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: true,
        },
        FormRow {
            case: "a service principal, named as a service's published host",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({"Service": "sns.amazonaws.com"});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: true,
        },
        FormRow {
            case: "a federated provider, named by its own ARN",
            policy: |arn| {
                let mut statement = grant(arn);
                let provider = format!("arn:aws:iam::{OTHER_ACCOUNT}:saml-provider/Corp");
                statement["Principal"] = json!({"Federated": provider});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: true,
        },
        FormRow {
            case: "a canonical user, named by an id of the published length",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({"CanonicalUser": canonical_user_id()});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: true,
        },
        FormRow {
            case: "a principal written bare, which the language defines for the wildcard alone",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!(format!("arn:aws:iam::{OTHER_ACCOUNT}:root"));
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a principal map keyed by a type the language does not define",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({"Everyone": "*"});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a service principal that is no published host",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({"Service": "sns"});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "a canonical user id one character short of the published length",
            policy: |arn| {
                let mut statement = grant(arn);
                let short = canonical_user_id();
                statement["Principal"] = json!({"CanonicalUser": &short[1..]});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
        FormRow {
            case: "an account principal that is no account and no identity ARN",
            policy: |arn| {
                let mut statement = grant(arn);
                statement["Principal"] = json!({"AWS": "nobody"});
                json!({"Version": CURRENT_VERSION, "Statement": [statement]}).to_string()
            },
            served: false,
        },
    ]
}

/// What a document STATES, in the parts a write stores exactly as they were supplied: its
/// policy-language version and its first statement's effect and action. The principal element
/// is left out on purpose — that is the one part the store rewrites, which the principal-form
/// table below pins.
fn stated_marks(document: &str) -> (Option<Value>, Option<Value>, Option<Value>) {
    let parsed: Value = serde_json::from_str(document).unwrap_or(Value::Null);
    let statement = match parsed.get("Statement") {
        Some(Value::Array(statements)) => statements.first().cloned().unwrap_or(Value::Null),
        Some(statement) => statement.clone(),
        None => Value::Null,
    };
    (
        parsed.get("Version").cloned(),
        statement.get("Effect").cloned(),
        statement.get("Action").cloned(),
    )
}

/// A WRITE that uploads a value that is no resource-based policy document is refused as the
/// attribute value it supplied, and the policy in force is left as it was; a document the
/// grammar admits is stored.
#[tokio::test]
async fn a_write_stores_only_a_resource_based_policy_document() {
    for (index, row) in form_rows().into_iter().enumerate() {
        let router = emulator();
        let name = format!("policy-form-write-{index}");
        let url = create_ok(&router, &name, &json!({})).await;
        let arn = expected_arn(&name);

        // The policy in force before the call: a document this service stores, told apart from
        // every document the rows supply by its own statement id, so a refused row asserts the
        // call changed nothing and a served row asserts the write really replaced it.
        let mut held_statement = grant(&arn);
        held_statement["Sid"] = json!("held-before-the-row");
        let held = json!({"Version": CURRENT_VERSION, "Statement": [held_statement]}).to_string();
        let _ = ok(
            &router,
            "SetQueueAttributes",
            json!({"QueueUrl": &url, "Attributes": {"Policy": &held}}),
        )
        .await;
        let before = all_attributes(&router, &url).await.get("Policy").cloned();
        assert!(
            before.is_some(),
            "case {}: the queue must hold the policy the setup wrote",
            row.case
        );

        let supplied = (row.policy)(&arn);
        let (status, parsed) = call(
            &router,
            "SetQueueAttributes",
            &json!({"QueueUrl": &url, "Attributes": {"Policy": &supplied}}),
        )
        .await;
        let stored = all_attributes(&router, &url).await.get("Policy").cloned();

        if row.served {
            assert_eq!(
                status, 200,
                "case {}: a document the grammar admits must be stored, got {status} with \
                 {parsed}",
                row.case
            );
            let stored = stored
                .unwrap_or_else(|| panic!("case {}: the queue reports no Policy", row.case));
            // The write took effect: the document in force is no longer the one the setup
            // wrote, and what it states is what THIS call supplied.
            assert_ne!(
                Some(&stored),
                before.as_ref(),
                "case {}: an accepted write must replace the policy in force, got {stored}",
                row.case
            );
            assert_eq!(
                stated_marks(&stored),
                stated_marks(&supplied),
                "case {}: expected the queue to report the document it was given \
                 ({supplied}), got {stored}",
                row.case
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, INVALID_ATTRIBUTE_VALUE, invalid_policy_message()),
            "case {}: expected the attribute-value refusal, got {status} with {parsed}",
            row.case
        );
        assert_eq!(
            stored, before,
            "case {}: a refused write must leave the policy in force as it was",
            row.case
        );
    }
}

/// The same rule on the CREATE, which uploads the same attribute: the queue is not created at
/// all, so the name resolves to nothing afterwards.
#[tokio::test]
async fn a_create_is_refused_for_a_value_that_is_no_policy_document() {
    for (index, row) in form_rows().into_iter().enumerate() {
        let router = emulator();
        let name = format!("policy-form-create-{index}");
        let arn = expected_arn(&name);
        let supplied = (row.policy)(&arn);
        let (status, parsed) = create(&router, &name, &json!({"Policy": &supplied})).await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {}: a document the grammar admits must create the queue, got {status} \
                 with {parsed}",
                row.case
            );
            // The created queue carries the document the create supplied, so the served half
            // of this table reads storage rather than a status.
            let url = parsed["QueueUrl"].as_str().unwrap_or_default().to_string();
            let stored = all_attributes(&router, &url).await.get("Policy").cloned();
            let stored = stored.unwrap_or_else(|| {
                panic!("case {}: the created queue reports no Policy", row.case)
            });
            assert_eq!(
                stated_marks(&stored),
                stated_marks(&supplied),
                "case {}: expected the queue to report the document it was created with \
                 ({supplied}), got {stored}",
                row.case
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, INVALID_ATTRIBUTE_VALUE, invalid_policy_message()),
            "case {}: expected the attribute-value refusal, got {status} with {parsed}",
            row.case
        );
        let (status, parsed) = call(&router, "GetQueueUrl", &json!({"QueueName": &name})).await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "QueueDoesNotExist"),
            "case {}: a refused create must leave no queue, got {status} with {parsed}",
            row.case
        );
    }
}

/// The refusal as a query-compatible SDK sees it: the legacy code of the class beside the
/// caller's fault.
#[tokio::test]
async fn the_refusal_reports_its_class_to_a_query_compatible_client() {
    let router = emulator();
    let name = "policy-form-query-mode";
    let url = create_ok(&router, name, &json!({})).await;

    let (status, headers, parsed) = call_in_query_mode(
        &router,
        "SetQueueAttributes",
        &json!({
            "QueueUrl": &url,
            "Attributes": {"Policy": json!({"Statement": []}).to_string()},
        }),
    )
    .await;
    let report = headers
        .get(QUERY_ERROR_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let expected = format!("{INVALID_ATTRIBUTE_VALUE};{SENDER_FAULT}");
    assert_eq!(
        (status, error_code(&parsed).as_str(), report.clone()),
        (400, INVALID_ATTRIBUTE_VALUE, Some(expected.clone())),
        "case a document stating no statement: expected HTTP 400 with {INVALID_ATTRIBUTE_VALUE} \
         and {QUERY_ERROR_HEADER} {expected:?}, got {status} with {parsed} and {report:?}"
    );
}

/// One row of the stored-principal-form table.
struct PrincipalRow {
    case: &'static str,
    /// The principal element the statement carries the entries under.
    element: &'static str,
    /// The principal TYPE the entries are keyed by inside that element.
    kind: &'static str,
    /// The entries as the caller writes them.
    written: Value,
    /// The value the stored document holds for that principal type.
    stored: Value,
}

/// The stored document holds a principal element the way a policy member states its values: a
/// list naming one principal collapses to that principal, a list naming several stays a list.
#[tokio::test]
async fn a_principal_list_naming_one_principal_is_stored_as_that_principal() {
    let own_root = format!("arn:aws:iam::{}:root", account());
    let other_root = format!("arn:aws:iam::{OTHER_ACCOUNT}:root");

    let rows: Vec<PrincipalRow> = vec![
        PrincipalRow {
            case: "a one-entry list under Principal",
            element: "Principal",
            kind: "AWS",
            written: json!([other_root.clone()]),
            stored: json!(other_root.clone()),
        },
        PrincipalRow {
            case: "the same principal written as the bare value",
            element: "Principal",
            kind: "AWS",
            written: json!(other_root.clone()),
            stored: json!(other_root.clone()),
        },
        PrincipalRow {
            case: "a one-entry list naming the account by its bare number",
            element: "Principal",
            kind: "AWS",
            written: json!([OTHER_ACCOUNT]),
            stored: json!(other_root.clone()),
        },
        PrincipalRow {
            case: "a one-entry list under NotPrincipal",
            element: "NotPrincipal",
            kind: "AWS",
            written: json!([other_root.clone()]),
            stored: json!(other_root.clone()),
        },
        PrincipalRow {
            case: "a one-entry list of a principal type this account does not own",
            element: "Principal",
            kind: "Service",
            written: json!(["sns.amazonaws.com"]),
            stored: json!("sns.amazonaws.com"),
        },
        PrincipalRow {
            case: "a two-entry list, which names two principals and stays a list",
            element: "Principal",
            kind: "AWS",
            written: json!([other_root.clone(), own_root.clone()]),
            stored: json!([other_root.clone(), own_root.clone()]),
        },
        PrincipalRow {
            case: "a three-entry list naming three principals",
            element: "Principal",
            kind: "AWS",
            written: json!([other_root.clone(), own_root.clone(), "*"]),
            stored: json!([other_root.clone(), own_root.clone(), "*"]),
        },
        PrincipalRow {
            case: "a three-entry list naming one principal over and over",
            element: "Principal",
            kind: "AWS",
            written: json!([other_root.clone(), OTHER_ACCOUNT, other_root.clone()]),
            stored: json!(other_root.clone()),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("policy-principal-form-{index}");
        let url = create_ok(&router, &name, &json!({})).await;
        let arn = expected_arn(&name);
        let document = json!({
            "Version": CURRENT_VERSION,
            "Statement": [{
                "Sid": "p00",
                "Effect": "Allow",
                row.element: {row.kind: row.written.clone()},
                "Action": "sqs:SendMessage",
                "Resource": &arn,
            }],
        });
        let _ = ok(
            &router,
            "SetQueueAttributes",
            json!({"QueueUrl": &url, "Attributes": {"Policy": document.to_string()}}),
        )
        .await;

        let reported = all_attributes(&router, &url)
            .await
            .get("Policy")
            .cloned()
            .unwrap_or_else(|| panic!("case {}: the queue reports no Policy", row.case));
        let parsed: Value = serde_json::from_str(&reported).unwrap_or_else(|error| {
            panic!(
                "case {}: the stored policy is not a document: {reported} ({error})",
                row.case
            )
        });
        let actual = parsed["Statement"][0][row.element][row.kind].clone();
        assert_eq!(
            actual, row.stored,
            "case {}: expected the principal element stored as {}, got {actual} in {reported}",
            row.case, row.stored
        );
    }
}
