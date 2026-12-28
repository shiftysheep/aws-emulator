// SPDX-License-Identifier: CC0-1.0

//! What `PutBucketPolicy` answers a statement that names no RESOURCES for its actions to
//! apply to, and what such a refusal says about WHERE in the document the fault is.
//!
//! The rule under test: the Amazon S3 User Guide's bucket-policy reference documents
//! `Resource` as a required element of a bucket-policy statement, so a statement naming no
//! value under it (nor under its `NotResource` complement) is refused `MalformedPolicy`
//! (HTTP 400) and nothing is stored. The sentence of that class is about the STATEMENT that
//! owes an element rather than about the element
//! (`service_com_amazonaws_s3_amazons3::state::STATEMENT_MISSING_ELEMENT_MESSAGE`) and so
//! names nothing of the submitted document at all — which is why the refusal LOCATES the
//! offending statement in the `<Detail>` of the same error document, the member every
//! policy-document refusal of this service says what it is about in, in the shape a refusal
//! about a statement that OWES AN ELEMENT is located by there: the statement — by the `Sid` it
//! states, or by the `NO_ID-<index>` placeholder S3 mints from its position for a statement
//! stating none — and the element it does not state.
//!
//! What the rule generalises over, and what the rows below therefore differ along: whether the
//! element is left out of the statement or carried and spelled empty (the empty string, the
//! empty list), whether it is the element or its complement that is spelled empty, whether the
//! statement states a `Sid`, which statement of a multi-statement document owes the element,
//! how the `Statement` element itself is written (one object or a list), how many actions the
//! statement names and in which form, and which principal type it grants to. The recorded case
//! that filed this — a CloudFront origin-access grant whose `Resource` element was dropped — is
//! one row among them.
//!
//! Beside them, the documents that DO name resources, including through the `NotResource`
//! complement the policy language admits: the clause is about a statement naming no resource
//! at all, not about the `Resource` spelling.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour, and every refused row is also pinned to have left the bucket's standing
//! policy exactly as it was.
//!
//! Beside that clause, the one about the PAIRS the policy language defines: each element it
//! admits a complement spelling of is a CHOICE, so a statement naming both spellings of one pair
//! is refused under the same code while either on its own is stored.

use service_com_amazonaws_s3_amazons3::state::MALFORMED_POLICY_CODE;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, get_bucket_policy, put_bucket_policy, router};
use super::bucket_public_access_block::allow_public_access;

/// The bucket every row is put on.
const BUCKET: &str = "statement-element-bucket";

/// The `<Message>` S3 refuses a statement that owes an element it itself requires of a
/// bucket-policy statement with, written out here rather than taken from the code under test.
const STATEMENT_MISSING_ELEMENT: &str = "Statement is missing required element";

/// The `<Detail>` such a refusal locates the statement in: the statement — by the `Sid` it
/// states, or by the `NO_ID-<index>` placeholder S3 mints from its position for a statement
/// stating none — and the element it does not state, written out here rather than taken from
/// the code under test.
fn located(statement: &str) -> Option<String> {
    Some(format!(
        "Statement \"{statement}\" is missing \"Resource\" element"
    ))
}

/// The ARN of the objects of [`BUCKET`] — what a statement that DOES name resources names.
fn object_arn() -> String {
    format!("arn:aws:s3:::{BUCKET}/*")
}

/// A document the bucket takes, which every refused row is asserted to have left in place.
fn baseline() -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "ReadTheObjects",
            "Effect": "Allow",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": object_arn(),
        }],
    })
    .to_string()
}

/// Stand the bucket up with the baseline policy stored on it.
///
/// Block Public Access is lifted because most rows grant to the wildcard principal, which that
/// guardrail would deny on its own — for reasons this suite is not about.
async fn bucket_with_baseline() -> MultiServiceRouter {
    let router = router();
    let created = create_bucket(&router, BUCKET, None, None).await;
    assert_eq!(
        created.status,
        200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    allow_public_access(&router, BUCKET).await;
    let stored = put_bucket_policy(&router, BUCKET, &baseline()).await;
    assert_eq!(
        stored.status,
        204,
        "the baseline document must be stored, got {} with body {:?}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
    router
}

/// The bucket's stored policy must still be the baseline — what a refused put leaves behind.
async fn the_baseline_is_still_stored(router: &MultiServiceRouter, case: &str) {
    let read = get_bucket_policy(router, BUCKET).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: the bucket's own policy must still be readable, got {} with body {:?}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        String::from_utf8_lossy(&read.body),
        baseline(),
        "case {case:?}: a refused put must leave the stored policy as it was"
    );
}

/// The rows a statement naming no resources is refused on: what to call the case, the document
/// the row puts, and the `<Detail>` the refusal locates the offending statement in.
fn rows_naming_no_resource() -> Vec<(&'static str, String, Option<String>)> {
    vec![
        (
            // The recorded case: the console's CloudFront origin-access grant with its
            // `Resource` element dropped.
            "a service grant whose Resource element is left out",
            serde_json::json!({
                "Version": "2008-10-17",
                "Id": "PolicyForCloudFrontPrivateContent",
                "Statement": [{
                    "Sid": "AllowCloudFrontServicePrincipal",
                    "Effect": "Allow",
                    "Principal": {"Service": "cloudfront.amazonaws.com"},
                    "Action": "s3:GetObject",
                }],
            })
            .to_string(),
            located("AllowCloudFrontServicePrincipal"),
        ),
        (
            "the element carried and spelled as the empty string",
            serde_json::json!({
                "Statement": [{
                    "Sid": "EmptyResource",
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:GetObject",
                    "Resource": "",
                }],
            })
            .to_string(),
            located("EmptyResource"),
        ),
        (
            "the element carried and naming an empty list",
            serde_json::json!({
                "Statement": [{
                    "Sid": "NoResources",
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": ["s3:GetObject", "s3:PutObject"],
                    "Resource": [],
                }],
            })
            .to_string(),
            located("NoResources"),
        ),
        (
            "the complement carried and naming nothing",
            serde_json::json!({
                "Statement": [{
                    "Sid": "EmptyComplement",
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": "s3:DeleteObject",
                    "NotResource": [],
                }],
            })
            .to_string(),
            located("EmptyComplement"),
        ),
        (
            "a statement stating no Sid",
            serde_json::json!({
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": "*"},
                    "Action": "s3:GetObject",
                }],
            })
            .to_string(),
            located("NO_ID-0"),
        ),
        (
            "the SECOND statement stating no Sid, named by its own position",
            serde_json::json!({
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": "s3:GetObject",
                        "Resource": object_arn(),
                    },
                    {
                        "Effect": "Deny",
                        "Principal": "*",
                        "Action": "s3:DeleteObject",
                    },
                ],
            })
            .to_string(),
            located("NO_ID-1"),
        ),
        (
            "the SECOND statement of a document owes the element",
            serde_json::json!({
                "Statement": [
                    {
                        "Sid": "First",
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": "s3:GetObject",
                        "Resource": object_arn(),
                    },
                    {
                        "Sid": "Second",
                        "Effect": "Deny",
                        "Principal": "*",
                        "Action": "s3:DeleteObject",
                    },
                ],
            })
            .to_string(),
            located("Second"),
        ),
        (
            "the Statement element written as ONE object rather than a list",
            serde_json::json!({
                "Statement": {
                    "Sid": "LoneObject",
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:ListBucket",
                },
            })
            .to_string(),
            located("LoneObject"),
        ),
    ]
}

/// The rows a document that DOES name resources is stored on: the case, the document the row
/// puts, and the bytes a later read serves it back as.
///
/// What is stored is S3's own rendering of the policy the document expresses rather than the
/// bytes the request carried, so an element the policy language types "String or Array of
/// strings" that holds ONE value is written back as that value — which one row here spans.
fn rows_naming_resources() -> Vec<(&'static str, String, String)> {
    let one_resource_listed = serde_json::json!({
        "Statement": [{
            "Sid": "DenyEverythingElse",
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:GetObject",
            "NotResource": [object_arn()],
        }],
    })
    .to_string();
    let one_resource_written = serde_json::json!({
        "Statement": [{
            "Sid": "DenyEverythingElse",
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:GetObject",
            "NotResource": object_arn(),
        }],
    })
    .to_string();
    let read_the_objects = serde_json::json!({
        "Statement": [{
            "Sid": "Read",
            "Effect": "Allow",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": object_arn(),
        }],
    })
    .to_string();
    vec![
        (
            "the element naming the objects",
            read_the_objects.clone(),
            read_the_objects,
        ),
        (
            "the complement naming resources outside the grant",
            one_resource_listed,
            one_resource_written,
        ),
    ]
}

#[tokio::test]
async fn a_statement_naming_no_resource_is_refused_locating_that_statement() {
    let router = bucket_with_baseline().await;
    for (case, document, located) in rows_naming_no_resource() {
        let answer = put_bucket_policy(&router, BUCKET, &document).await;
        let body = String::from_utf8_lossy(&answer.body).to_string();
        assert_eq!(
            (
                answer.status,
                answer.error_code(),
                answer.error_message(),
                answer.element("Detail")
            ),
            (
                400,
                MALFORMED_POLICY_CODE.to_string(),
                STATEMENT_MISSING_ELEMENT.to_string(),
                located.clone()
            ),
            "case {case:?}: expected HTTP 400 {MALFORMED_POLICY_CODE} \
             {STATEMENT_MISSING_ELEMENT:?} with the Detail {located:?}, got {} with body \
             {body:?}",
            answer.status
        );
        the_baseline_is_still_stored(&router, case).await;
    }
}

#[tokio::test]
async fn a_statement_naming_resources_is_stored() {
    let router = bucket_with_baseline().await;
    for (case, document, stored) in rows_naming_resources() {
        let answer = put_bucket_policy(&router, BUCKET, &document).await;
        assert_eq!(
            answer.status,
            204,
            "case {case:?}: the document names resources and must be stored, got {} with body \
             {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let read = get_bucket_policy(&router, BUCKET).await;
        assert_eq!(
            (read.status, String::from_utf8_lossy(&read.body).to_string()),
            (200, stored.clone()),
            "case {case:?}: the stored document must read back as {stored:?}, got {} with body \
             {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}

/// The statement the row below submits: `members` are the elements it carries beyond the
/// `Effect` every statement states, as the document spells them.
fn statement_carrying(members: serde_json::Value) -> String {
    let mut statement = serde_json::json!({ "Sid": "Pairing", "Effect": "Allow" });
    let object = statement
        .as_object_mut()
        .expect("the statement is a JSON object");
    for (element, value) in members
        .as_object()
        .expect("the members are a JSON object")
        .clone()
    {
        object.insert(element, value);
    }
    serde_json::json!({ "Statement": [statement] }).to_string()
}

/// RULE: each element of a statement the policy language defines a COMPLEMENT spelling of is a
/// CHOICE — the element names what the statement is about and the complement everything it is
/// not — so a statement naming BOTH spellings of one pair states two scopes at once and is
/// refused `MalformedPolicy` (HTTP 400) naming the element it already held, while either spelling
/// on its own is stored.
///
/// The rows span what the rule generalises over: each of the three pairs the language defines
/// (`Principal`/`NotPrincipal`, `Action`/`NotAction`, `Resource`/`NotResource`), with the
/// element alone and the complement alone beside each conflict as the controls that are stored.
#[tokio::test]
async fn a_statement_naming_both_spellings_of_one_element_is_refused() {
    let router = bucket_with_baseline().await;
    let objects = object_arn();

    // (case, the elements the statement carries beyond its Effect, the element of the pair the
    // refusal names — none for a row that is stored).
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "a statement naming both Action and NotAction",
            statement_carrying(serde_json::json!({
                "Principal": "*",
                "Action": "s3:GetObject",
                "NotAction": "s3:PutObject",
                "Resource": objects.clone(),
            })),
            Some("Action"),
        ),
        (
            "a statement naming NotAction alone",
            statement_carrying(serde_json::json!({
                "Principal": "*",
                "NotAction": "s3:PutObject",
                "Resource": objects.clone(),
            })),
            None,
        ),
        (
            "a statement naming Action alone",
            statement_carrying(serde_json::json!({
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects.clone(),
            })),
            None,
        ),
        (
            "a statement naming both Principal and NotPrincipal",
            statement_carrying(serde_json::json!({
                "Principal": "*",
                "NotPrincipal": { "AWS": "*" },
                "Action": "s3:GetObject",
                "Resource": objects.clone(),
            })),
            Some("Principal"),
        ),
        (
            "a statement naming both Resource and NotResource",
            statement_carrying(serde_json::json!({
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects.clone(),
                "NotResource": objects,
            })),
            Some("Resource"),
        ),
    ];

    for (case, document, conflict) in rows {
        let answer = put_bucket_policy(&router, BUCKET, &document).await;
        let Some(element) = conflict else {
            assert_eq!(
                answer.status,
                204,
                "case {case:?}: one spelling of a pair is a policy S3 stores, got {} with body \
                 {:?}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            // The stored policy is now that row's, so the baseline goes back on before the next
            // refused row asserts what a refusal leaves behind.
            let restored = put_bucket_policy(&router, BUCKET, &baseline()).await;
            assert_eq!(
                restored.status,
                204,
                "case {case:?}: the baseline must go back on, got {} with body {:?}",
                restored.status,
                String::from_utf8_lossy(&restored.body)
            );
            continue;
        };
        let expected = format!("Statement/policy already has instance of {element}");
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (
                400,
                MALFORMED_POLICY_CODE.to_string(),
                expected.clone()
            ),
            "case {case:?}: expected HTTP 400 {MALFORMED_POLICY_CODE} {expected:?}, got {} with \
             body {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        the_baseline_is_still_stored(&router, case).await;
    }
}
