// SPDX-License-Identifier: CC0-1.0

//! What `GetProductSharingPolicy` reports for a sub-resource that EXISTS, and what it
//! reports once that sub-resource is gone.
//!
//! The rule under test, over `PUT`/`GET`/`DELETE
//! /products/{productId}/sharingpolicy`: a read of a sub-resource reports the record the
//! store holds for it and nothing more — the stored `policyDocument` byte for byte, and
//! the tag set the sub-resource carries with the `tags` member PRESENT even when that set
//! is empty — and once the sub-resource is removed the same read reports its absence with
//! the modelled `ResourceNotFoundException` (404), carrying the wire error type in
//! `x-amzn-errortype` and the service's fixed sentence, rather than the record it reported
//! before.
//!
//! Three things a client reads off that answer are pinned together here because one read
//! carries all three: the document's own form (a one-valued element of the policy language's
//! "String or Array of strings" kind is reported as the string, a many-valued one as the
//! list — `sharing_policy_document_rendering.rs` is that clause's own suite), the presence
//! of `tags`, and the refusal that follows a removal.
//!
//! The rows span the class rather than one recorded document: they differ in WHICH
//! string-or-array element arrived one-valued, in whether an element stays a list, in the
//! whitespace between the tokens, in the number of statements, and in the size of the tag
//! set the policy carries — the empty one included.

use serde_json::{json, Value};

use crate::product_harness::{Answer, Emulator};

/// The `ResourceNotFoundException` message for a product that carries no sharing policy.
/// The whole sentence is fixed text: the sub-resource the request addressed is the one
/// thing missing, and the product it belongs to is named by the URI the caller wrote.
const SHARING_POLICY_NOT_FOUND: &str = "Sharing policy does not exist";

/// The modelled error a read of a missing resource is refused with, from
/// `smithy_query(query="operation", operation="GetProductSharingPolicy")`:
/// `ResourceNotFoundException`, `@httpError 404`.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// One account a shared product may be read by; the rows do not differ in its value.
const READER: &str = "arn:aws:iam::111122223333:root";

/// One row: the document a put carries, the document a read must report for it, and the
/// tag set the put gives the policy.
struct ReadBack {
    case: &'static str,
    submitted: String,
    /// Written out rather than computed, so the assertion does not restate the service's
    /// own rendering of the document.
    reported: String,
    tags: Value,
}

fn read_backs() -> Vec<ReadBack> {
    vec![
        ReadBack {
            case: "a single-action statement already written as a scalar, no tags",
            submitted: format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER}\"}},\"Action\":\"apiportal:GetProduct\",\
                 \"Resource\":\"*\"}}]}}"
            ),
            reported: format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER}\"}},\"Action\":\"apiportal:GetProduct\",\
                 \"Resource\":\"*\"}}]}}"
            ),
            tags: json!({}),
        },
        ReadBack {
            case: "a single-action statement submitted as a one-element list, one tag",
            submitted: format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER}\"}},\"Action\":[\"apiportal:GetProduct\"]}}]}}"
            ),
            reported: format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER}\"}},\"Action\":\"apiportal:GetProduct\"}}]}}"
            ),
            tags: json!({"team": "payments"}),
        },
        ReadBack {
            case: "a one-element principal list and a one-element Resource list, three tags",
            submitted: format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":[\"{READER}\"]}},\"Action\":\"apiportal:GetProduct\",\
                 \"Resource\":[\"arn:aws:apiportal:us-west-2:000000000000:products/p000000001\"]\
                 }}]}}"
            ),
            reported: format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER}\"}},\"Action\":\"apiportal:GetProduct\",\
                 \"Resource\":\"arn:aws:apiportal:us-west-2:000000000000:products/p000000001\"\
                 }}]}}"
            ),
            tags: json!({"team": "payments", "tier": "gold", "env": "staging"}),
        },
        ReadBack {
            case: "a two-action statement, which stays a list, no tags",
            submitted: format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER}\"}},\"Action\":[ \"apiportal:GetProduct\" , \
                 \"apiportal:ListProducts\" ]}}]}}"
            ),
            reported: format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER}\"}},\"Action\":[\"apiportal:GetProduct\",\
                 \"apiportal:ListProducts\"]}}]}}"
            ),
            tags: json!({"tier": "gold"}),
        },
        ReadBack {
            case: "two statements indented across lines, one of them a Deny",
            submitted: format!(
                "{{\n  \"Version\" : \"2012-10-17\" ,\n  \"Statement\" : [\n    {{\n      \
                 \"Effect\" : \"Allow\" ,\n      \"Principal\" : {{ \"AWS\" : \"{READER}\" }} ,\n \
                 \"Action\" : [ \"apiportal:GetProduct\" ]\n    }} ,\n    {{\n      \
                 \"Effect\" : \"Deny\" ,\n      \"Principal\" : {{ \"AWS\" : \"*\" }} ,\n      \
                 \"NotAction\" : [ \"apiportal:ListProducts\" ]\n    }}\n  ]\n}}"
            ),
            reported: format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER}\"}},\"Action\":\"apiportal:GetProduct\"}},\
                 {{\"Effect\":\"Deny\",\"Principal\":{{\"AWS\":\"*\"}},\
                 \"NotAction\":\"apiportal:ListProducts\"}}]}}"
            ),
            tags: json!({}),
        },
    ]
}

/// The short name of the wire error type the answer names in `x-amzn-errortype`, the header
/// `restJson1` resolves an error shape from. A service may spell it as a shape id, so the
/// part after `#` is what a client reads.
fn error_type_name(answer: &Answer) -> &str {
    let raw = answer.error_type.as_str();
    raw.rsplit('#').next().unwrap_or(raw)
}

/// Assert `answer` is the modelled refusal for a product that carries no sharing policy:
/// the 404, the wire error type, the fixed sentence, and none of the record a read reported
/// while the policy was there.
fn assert_policy_missing(case: &str, answer: &Answer, product_id: &str) {
    assert_eq!(
        (
            answer.status,
            error_type_name(answer),
            answer.error_code(),
            answer.message(),
        ),
        (404, NOT_FOUND_CODE, NOT_FOUND_CODE, SHARING_POLICY_NOT_FOUND),
        "case {case:?}: expected 404 {NOT_FOUND_CODE} {SHARING_POLICY_NOT_FOUND:?}, got {} \
         type {:?} with {:?}",
        answer.status,
        answer.error_type,
        answer.body
    );
    // The sentence is fixed text, so nothing of the request is interpolated into it: the
    // product is already named by the URI the caller wrote.
    assert!(
        !answer.message().contains(product_id),
        "case {case:?}: the refusal must echo no part of the request, got {:?}",
        answer.message()
    );
    // The removed record is not reported alongside the refusal.
    assert!(
        answer.body["policyDocument"].is_null() && answer.body["tags"].is_null(),
        "case {case:?}: the refusal must report no policy, got {:?}",
        answer.body
    );
}

/// For every row: the read reports the stored document and the policy's own tag set — the
/// `tags` member present even for a policy carrying none — and once the policy is removed
/// the same read refuses with the modelled 404 instead of the record it had been reporting.
#[tokio::test]
async fn a_policy_is_read_back_as_stored_and_refused_once_removed() {
    let emulator = Emulator::new();

    for ReadBack {
        case,
        submitted,
        reported,
        tags,
    } in read_backs()
    {
        let product_id = emulator.product_with_name(case).await;

        // A product that was never given a policy already answers the refusal, so the one
        // a removal leaves behind can be compared against it.
        let never = emulator.get_product_sharing_policy(&product_id).await;
        assert_policy_missing(&format!("{case}, before any put"), &never, &product_id);

        // `Tags` is `@length(min: 1)` on the way IN, so a row whose policy carries no tags
        // omits the member rather than supplying an empty map — which is the whole point:
        // a put that names no tag is still read back with `tags` present and empty.
        let mut request = json!({"policyDocument": submitted});
        if tags.as_object().is_some_and(|map| !map.is_empty()) {
            request["tags"] = tags.clone();
        }
        let put = emulator.put_product_sharing_policy(&product_id, &request).await;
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
            read.string("productId"),
            product_id,
            "case {case:?}: the read must report the product the URI named, got {:?}",
            read.body
        );
        assert_eq!(
            read.string("policyDocument"),
            reported,
            "case {case:?}: the read must report the stored document, got {:?}",
            read.string("policyDocument")
        );
        // `tags` is PRESENT in every case: an empty map says "this policy carries no tags",
        // which a missing member cannot say.
        assert!(
            read.body["tags"].is_object(),
            "case {case:?}: the read must report a tags map, got {:?}",
            read.body
        );
        assert_eq!(
            read.body["tags"], tags,
            "case {case:?}: expected tags {tags:?}, got {:?}",
            read.body["tags"]
        );

        let deleted = emulator.delete_product_sharing_policy(&product_id).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: DeleteProductSharingPolicy must answer 204, got {} with {:?}",
            deleted.status, deleted.body
        );

        let gone = emulator.get_product_sharing_policy(&product_id).await;
        assert_policy_missing(&format!("{case}, after the removal"), &gone, &product_id);
        // A sub-resource that was removed and one that never existed are the same absence,
        // so the two refusals are the same answer.
        assert_eq!(
            (gone.status, gone.error_type.as_str(), gone.message()),
            (never.status, never.error_type.as_str(), never.message()),
            "case {case:?}: a removed policy and one never written must read alike, got {} \
             {:?} against {} {:?}",
            gone.status,
            gone.body,
            never.status,
            never.body
        );

        // The 404 reports an absence, not a tombstone: sharing the product again is
        // accepted and read back exactly as before.
        let again = emulator
            .put_product_sharing_policy(&product_id, &json!({"policyDocument": submitted}))
            .await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: the product must be shareable again, got {} with {:?}",
            again.status, again.body
        );
        let reread = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            (reread.status, reread.string("policyDocument")),
            (200, reported.as_str()),
            "case {case:?}: the re-shared policy must read back as stored, got {} with {:?}",
            reread.status,
            reread.body
        );
        // The removed policy's tags went with it: the sub-resource written afresh carries
        // only what this put gave it, which is nothing.
        assert_eq!(
            reread.body["tags"],
            json!({}),
            "case {case:?}: a policy written afresh must carry no tag of the removed one, \
             got {:?}",
            reread.body["tags"]
        );
    }
}
