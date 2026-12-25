// SPDX-License-Identifier: CC0-1.0

//! What `GetProductSharingPolicy` reports a stored `policyDocument` AS: the service's own
//! rendering of the policy a put accepted, not the bytes the caller submitted.
//!
//! The rule under test, over `PUT`/`GET /products/{productId}/sharingpolicy`: an accepted
//! policy document is reported with the whitespace BETWEEN its JSON tokens dropped and an
//! element the policy language types as "String or Array of strings" written as that string
//! when it arrived as a one-element array, while every value the document declares — its
//! version, effects, principals, actions, resources and conditions, their types, their
//! spellings, the order of the members and every byte INSIDE a string literal — is the
//! caller's own. The rendering is a fixed point, so a caller that puts back what it read
//! sees the same bytes again.
//!
//! The length bound is judged against the document as SUBMITTED (`PolicyDocument`'s
//! `@length(min: 1, max: 307200)`), so a document padded with insignificant whitespace up
//! to that ceiling is accepted and then reported in the shorter rendered form.
//!
//! Each table spans the class rather than one document: the rows differ in WHERE the
//! whitespace sits, in which element arrived as a one-element list, in the type and
//! spelling of the values around it, and — for the padded table — in SIZE, up to the
//! published ceiling.

use serde_json::{json, Value};

use crate::product_harness::{Answer, Emulator};

/// `PolicyDocument`'s modelled `@length` ceiling, from
/// `smithy_query(query="shape", shape="PolicyDocument")`.
const POLICY_DOCUMENT_MAX: usize = 307_200;

/// One account a shared product may be read by; the value itself is not what the rows
/// differ in.
const READER_ACCOUNT: &str = "arn:aws:iam::111122223333:root";

/// The `policyDocument` a read reports.
fn reported_document(answer: &Answer) -> &str {
    answer.string("policyDocument")
}

/// One row: the document a put carries, and the document a read must report for it.
struct Rendering {
    case: &'static str,
    submitted: String,
    reported: String,
}

/// The rows, in the order the rule's clauses were stated: whitespace between tokens,
/// one-element string-or-array elements, and everything the rendering must leave alone.
fn renderings() -> Vec<Rendering> {
    let row = |case: &'static str, submitted: String, reported: String| Rendering {
        case,
        submitted,
        reported,
    };
    vec![
        row(
            "whitespace between every token, the way a caller indents a file",
            format!(
                "{{\n    \"Version\" : \"2012-10-17\" ,\n    \"Statement\" : [\n        {{\n \
                 \"Effect\" : \"Allow\" ,\n            \"Principal\" : {{ \"AWS\" : \
                 \"{READER_ACCOUNT}\" }} ,\n            \"Action\" : \"apiportal:GetProduct\"\n \
                 }}\n    ]\n}}"
            ),
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER_ACCOUNT}\"}},\
                 \"Action\":\"apiportal:GetProduct\"}}]}}"
            ),
        ),
        row(
            "a run of spaces inside the object, after the last member",
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:GetProduct\"}}]{}}}",
                " ".repeat(64)
            ),
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:GetProduct\"}}]}}"
            ),
        ),
        row(
            "tabs and carriage returns, which are whitespace too",
            format!(
                "{{\r\n\t\"Statement\":\t[{{\t\"Effect\":\"Deny\",\r\n\t\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\t\"Action\":\"apiportal:ListProducts\"}}]\r\n}}"
            ),
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Deny\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:ListProducts\"}}]}}"
            ),
        ),
        row(
            "a one-element Action list, written as the action it names",
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":[\"apiportal:GetProduct\"]}}]}}"
            ),
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:GetProduct\"}}]}}"
            ),
        ),
        row(
            "a one-element NotAction list, the complement of the same element",
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"NotAction\":[ \"apiportal:DeleteProduct\" \
                 ]}}]}}"
            ),
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"NotAction\":\"apiportal:DeleteProduct\"}}]}}"
            ),
        ),
        row(
            "a one-element principal list and a one-element Resource list",
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":[\"{READER_ACCOUNT}\"]}},\"Action\":\"apiportal:GetProduct\",\
                 \"Resource\":[\"*\"]}}]}}"
            ),
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:GetProduct\",\
                 \"Resource\":\"*\"}}]}}"
            ),
        ),
        row(
            "a two-element Action list, which stays a list",
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":[ \"apiportal:GetProduct\" , \
                 \"apiportal:ListProducts\" ]}}]}}"
            ),
            format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":[\"apiportal:GetProduct\",\
                 \"apiportal:ListProducts\"]}}]}}"
            ),
        ),
        row(
            "a one-statement list, which stays a list, and a statement object, \
             which stays an object",
            format!(
                "{{ \"Statement\" : {{ \"Effect\":\"Allow\", \"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}}, \"Action\":\"apiportal:GetProduct\" }} }}"
            ),
            format!(
                "{{\"Statement\":{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:GetProduct\"}}}}"
            ),
        ),
        row(
            "the members in an order of the caller's own, which is kept",
            format!(
                "{{ \"Statement\" : [ {{ \"Sid\" : \"ShareWithPartner\" , \"Action\" : \
                 \"apiportal:GetProduct\" , \"Principal\" : {{ \"AWS\" : \"{READER_ACCOUNT}\" }} \
                 , \"Effect\" : \"Allow\" }} ] , \"Version\" : \"2008-10-17\" }}"
            ),
            format!(
                "{{\"Statement\":[{{\"Sid\":\"ShareWithPartner\",\
                 \"Action\":\"apiportal:GetProduct\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Effect\":\"Allow\"}}],\
                 \"Version\":\"2008-10-17\"}}"
            ),
        ),
        row(
            "whitespace, escapes and non-ASCII INSIDE a string literal, every byte kept",
            format!(
                "{{ \"Statement\" : [ {{ \"Sid\" : \"shared with  café \\\"partner\\\"\\tteam\" , \
                 \"Effect\" : \"Allow\" , \"Principal\" : {{ \"AWS\" : \"{READER_ACCOUNT}\" }} , \
                 \"Action\" : \"apiportal:GetProduct\" }} ] }}"
            ),
            format!(
                "{{\"Statement\":[{{\"Sid\":\"shared with  café \\\"partner\\\"\\tteam\",\
                 \"Effect\":\"Allow\",\"Principal\":{{\"AWS\":\"{READER_ACCOUNT}\"}},\
                 \"Action\":\"apiportal:GetProduct\"}}]}}"
            ),
        ),
        row(
            "a Condition clause, whose operator, key and values are the caller's",
            "{ \"Statement\" : [ { \"Effect\" : \"Allow\" , \"Principal\" : \
             { \"AWS\" : \"*\" } , \"Action\" : \"apiportal:GetProduct\" , \
             \"Condition\" : { \"StringEquals\" : { \"aws:PrincipalOrgID\" : \
             [ \"o-abc123\" ] } , \"Bool\" : { \"aws:SecureTransport\" : \"true\" } } \
             } ] , \"Version\" : \"2012-10-17\" }"
                .to_string(),
            "{\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":{\"AWS\":\"*\"},\
             \"Action\":\"apiportal:GetProduct\",\"Condition\":{\"StringEquals\":\
             {\"aws:PrincipalOrgID\":[\"o-abc123\"]},\"Bool\":{\"aws:SecureTransport\":\
             \"true\"}}}],\"Version\":\"2012-10-17\"}"
                .to_string(),
        ),
        row(
            "a document that already arrives rendered, which is left alone",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": READER_ACCOUNT},
                    "Action": "apiportal:GetProduct",
                    "Resource": "*",
                }],
            })
            .to_string(),
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": READER_ACCOUNT},
                    "Action": "apiportal:GetProduct",
                    "Resource": "*",
                }],
            })
            .to_string(),
        ),
    ]
}

/// Every row's document is stored as the service's rendering of it and reported that way,
/// and putting back what was read changes nothing.
#[tokio::test]
async fn a_read_reports_the_rendering_of_the_document_that_was_put() {
    let emulator = Emulator::new();

    for Rendering {
        case,
        submitted,
        reported,
    } in renderings()
    {
        let product_id = emulator.product_with_name(case).await;
        let put = emulator
            .put_sharing_policy_document(&product_id, &submitted)
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: PutProductSharingPolicy must answer 200, got {} with {:?}",
            put.status, put.body
        );

        let read = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetProductSharingPolicy must answer 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            reported_document(&read),
            reported,
            "case {case:?}: the read must report the rendering of the submitted document, \
             got {:?}",
            reported_document(&read)
        );

        // The rendering is a fixed point: re-putting what the read reported leaves the
        // same bytes stored, so a client that re-applies what it read sees no drift.
        let again = emulator
            .put_sharing_policy_document(&product_id, &reported)
            .await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: putting back the reported document must answer 200, got {} \
             with {:?}",
            again.status, again.body
        );
        let reread = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            reported_document(&reread),
            reported,
            "case {case:?}: rendering what was rendered must change nothing, got {:?}",
            reported_document(&reread)
        );
    }
}

/// A policy whose own content is fixed, padded with `padding` spaces inside the object
/// after its last member, so the only thing a row varies is the SIZE of the submission.
fn padded_document(padding: usize) -> String {
    let rendered = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
         {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:GetProduct\",\
         \"Resource\":\"arn:aws:apiportal:us-west-2:000000000000:products/p000000001\"}}]}}"
    );
    let close = rendered.len() - 1;
    format!("{}{}{}", &rendered[..close], " ".repeat(padding), &rendered[close..])
}

/// The rendering of every padded document above: the same policy with no padding at all.
fn padded_rendering() -> String {
    padded_document(0)
}

/// The document's SIZE is judged on the submission and its rendering is what a read
/// reports: a document padded with insignificant whitespace up to the published ceiling is
/// accepted and read back in the shorter rendered form.
#[tokio::test]
async fn a_document_padded_to_the_ceiling_is_read_back_rendered() {
    let emulator = Emulator::new();
    let rendered = padded_rendering();

    // The rows span the size class up to `PolicyDocument`'s own ceiling: no padding, a
    // little, half the ceiling, and a submission of exactly the most characters the member
    // admits.
    let sizes: Vec<(&str, usize)> = vec![
        ("no padding at all", rendered.len()),
        ("a short run of padding", rendered.len() + 32),
        ("half the published ceiling", POLICY_DOCUMENT_MAX / 2),
        ("exactly the published ceiling", POLICY_DOCUMENT_MAX),
    ];

    for (case, length) in sizes {
        let submitted = padded_document(length - rendered.len());
        assert_eq!(
            submitted.len(),
            length,
            "case {case:?}: the padded document must be {length} characters, got {}",
            submitted.len()
        );

        let product_id = emulator.product_with_name(case).await;
        let put = emulator
            .put_sharing_policy_document(&product_id, &submitted)
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: a document of {length} characters must be accepted, got {} \
             with {:?}",
            put.status, put.body
        );

        let read = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            reported_document(&read),
            rendered,
            "case {case:?}: the read must report the {} character rendering, got {} \
             characters",
            rendered.len(),
            reported_document(&read).len()
        );
        assert_eq!(
            read.body["productId"],
            Value::String(product_id.clone()),
            "case {case:?}: the read must report the product it was asked for, got {:?}",
            read.body
        );
    }
}
