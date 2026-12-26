// SPDX-License-Identifier: CC0-1.0

//! A product's sharing policy end to end over HTTP: `PutProductSharingPolicy` ->
//! `GetProductSharingPolicy`, driven through the same router the emulator serves with.
//!
//! The rules under test:
//!
//! 1. The policy is a SUB-RESOURCE of the product the URI names: a put stores the
//!    document under that product and the read answers the service's rendering of what was
//!    stored, a put REPLACES the whole document, and `tags` are added or updated the way
//!    every other tagging path of this service applies them.
//! 2. What a read reports is this service's RENDERING of the accepted policy, not the
//!    bytes the caller submitted: the whitespace between the document's JSON tokens is
//!    gone and a one-element list of one string is written as that string, while every
//!    value, the member order, the `Statement` array and every byte inside a string
//!    literal are the caller's own (`sharing_policy_document_rendering.rs` is that rule's
//!    own suite; the rows below carry it alongside everything else a stored policy is).
//! 3. `policyDocument` is "the sharing policy as a JSON resource policy document", so a
//!    document outside the IAM JSON policy language is refused with the modelled
//!    `BadRequestException` (400) and the policy the product already carried is kept.
//! 4. The product and its policy are two resources: a product the service does not hold
//!    is one refusal, and a product that carries no policy is another, each the modelled
//!    `ResourceNotFoundException` (404).
//!
//! Every table spans the class rather than the one document a recording carried: the
//! accepted rows differ in which optional elements the document declares, in the form each
//! element takes and in the whitespace between their tokens, and the refused rows carry one
//! broken clause of the grammar each.

use serde_json::{json, Value};

use crate::product_harness::{Answer, Emulator};

/// The `ResourceNotFoundException` message for a product the service does not hold —
/// fixed text, the resource's name then `not found`, as this control plane words every
/// missing resource.
const PRODUCT_NOT_FOUND: &str = "Product not found";

/// The same refusal for the sub-resource: the product is there, the policy under it is
/// not.
const SHARING_POLICY_NOT_FOUND: &str = "Sharing policy does not exist";

/// The refusal of a `policyDocument` that is not a resource policy.
const INVALID_POLICY: &str = "Sharing policy is invalid";

/// One account a shared product may be read by; any ARN the IAM language admits as a
/// principal serves, so the value itself is not what the rows differ in.
const READER_ACCOUNT: &str = "arn:aws:iam::111122223333:root";

/// A document the grammar admits, with the text a read must report once it is stored: the
/// submitted document and this service's rendering of it, which is the same text for a
/// document already written that way.
struct Accepted {
    case: &'static str,
    /// The `policyDocument` the put carries.
    submitted: String,
    /// The `policyDocument` a read must report for it.
    reported: String,
}

/// A row whose submitted text already IS the rendering, so a read answers it byte for
/// byte: no whitespace between its tokens and no one-element list of one string in it.
fn kept(case: &'static str, submitted: String) -> Accepted {
    Accepted {
        case,
        reported: submitted.clone(),
        submitted,
    }
}

/// A row whose submitted text is not the rendering: `reported` is the text a read must
/// answer, written out rather than computed, so the assertion does not restate the
/// service's own rendering.
fn rendered_as(case: &'static str, submitted: String, reported: &str) -> Accepted {
    Accepted {
        case,
        submitted,
        reported: reported.to_string(),
    }
}

/// A document in the IAM JSON policy language, named by what makes it differ from the
/// others: the grammar admits every one of these, so each must be stored and read back as
/// this service renders it.
fn accepted_documents() -> Vec<Accepted> {
    vec![
        kept(
            "the form a sharing policy is written in: one statement, in a list",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Sid": "ShareWithPartner",
                    "Effect": "Allow",
                    "Principal": {"AWS": READER_ACCOUNT},
                    "Action": "apiportal:GetProduct",
                }],
            })
            .to_string(),
        ),
        kept(
            "a single statement written as an object rather than a list",
            json!({
                "Version": "2012-10-17",
                "Statement": {
                    "Effect": "Allow",
                    "Principal": {"AWS": READER_ACCOUNT},
                    "Action": ["apiportal:GetProduct", "apiportal:ListProducts"],
                },
            })
            .to_string(),
        ),
        kept(
            "no Version at all, which the language lets a document omit",
            json!({
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": [READER_ACCOUNT, "444455556666"]},
                    "Action": "apiportal:GetProduct",
                }],
            })
            .to_string(),
        ),
        kept(
            "the legacy policy version",
            json!({
                "Version": "2008-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": READER_ACCOUNT},
                    "NotAction": "apiportal:DeleteProduct",
                }],
            })
            .to_string(),
        ),
        kept(
            "several statements, one of them an explicit deny",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Action": "apiportal:GetProduct",
                        "Resource": "*",
                    },
                    {
                        "Effect": "Deny",
                        "NotPrincipal": {"AWS": READER_ACCOUNT},
                        "Action": "apiportal:ListProducts",
                    },
                ],
            })
            .to_string(),
        ),
        rendered_as(
            "a document indented the way a caller writes one, token whitespace dropped",
            format!(
                "{{\n  \"Statement\" : [ {{ \"Effect\":\"Allow\",\n    \
                 \"Principal\": {{\"AWS\": \"{READER_ACCOUNT}\"}},\n    \
                 \"Action\" : \"apiportal:GetProduct\" }} ]\n}}"
            ),
            &format!(
                "{{\"Statement\":[{{\"Effect\":\"Allow\",\"Principal\":\
                 {{\"AWS\":\"{READER_ACCOUNT}\"}},\"Action\":\"apiportal:GetProduct\"}}]}}"
            ),
        ),
        rendered_as(
            "a one-element Action list, written as the action it names",
            format!(
                "{{\"Version\": \"2012-10-17\", \"Statement\": [{{\"Effect\": \"Allow\", \
                 \"Principal\": {{\"AWS\": [\"{READER_ACCOUNT}\"]}}, \
                 \"Action\": [\"apiportal:GetProduct\"], \"Resource\": [\"*\"]}}]}}"
            ),
            &format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Principal\":{{\"AWS\":\"{READER_ACCOUNT}\"}},\
                 \"Action\":\"apiportal:GetProduct\",\"Resource\":\"*\"}}]}}"
            ),
        ),
        rendered_as(
            "whitespace inside a string literal, which is the value's own and survives",
            "{ \"Statement\" : [ { \"Sid\" : \"share  with\\tpartner\" ,\n\
             \"Effect\" : \"Allow\" , \"Principal\" : { \"AWS\" : \"*\" } ,\n\
             \"Action\" : \"apiportal:GetProduct\" } ] }"
                .to_string(),
            "{\"Statement\":[{\"Sid\":\"share  with\\tpartner\",\"Effect\":\"Allow\",\
             \"Principal\":{\"AWS\":\"*\"},\"Action\":\"apiportal:GetProduct\"}]}",
        ),
        rendered_as(
            "a statement list of two kept as a list, and the member order kept as written",
            "{\n \"Statement\": [\n  {\"Action\": [\"apiportal:GetProduct\"],\n   \
             \"Principal\": {\"AWS\": \"*\"},\n   \"Effect\": \"Allow\"},\n  \
             {\"Effect\": \"Deny\",\n   \"Principal\": {\"AWS\": \"*\"},\n   \
             \"Action\": [\"apiportal:GetProduct\", \"apiportal:ListProducts\"]}\n ],\n \
             \"Version\": \"2012-10-17\"\n}"
                .to_string(),
            "{\"Statement\":[{\"Action\":\"apiportal:GetProduct\",\"Principal\":\
             {\"AWS\":\"*\"},\"Effect\":\"Allow\"},{\"Effect\":\"Deny\",\"Principal\":\
             {\"AWS\":\"*\"},\"Action\":[\"apiportal:GetProduct\",\
             \"apiportal:ListProducts\"]}],\"Version\":\"2012-10-17\"}",
        ),
    ]
}

/// A document the IAM policy grammar rejects, one broken clause each: the text is not
/// JSON, is JSON but not an object, declares no statement, carries a statement that is
/// not an object, a statement missing one of the three elements a resource policy
/// statement must carry, or declares a policy version that does not exist.
fn refused_documents() -> Vec<(&'static str, String)> {
    let statement = |value: Value| json!({"Statement": [value]}).to_string();
    vec![
        ("the text is not JSON at all", "{not json".to_string()),
        (
            "a single character, the shortest the length bound admits",
            "x".to_string(),
        ),
        ("a JSON scalar", "5".to_string()),
        ("a JSON string", "\"a policy\"".to_string()),
        (
            "a JSON array rather than the policy object",
            json!([{"Effect": "Allow"}]).to_string(),
        ),
        ("an object declaring no Statement", json!({}).to_string()),
        (
            "a Statement that holds no statement",
            json!({"Statement": []}).to_string(),
        ),
        (
            "a statement that is not an object",
            statement(json!("Allow everything")),
        ),
        (
            "a statement declaring no Effect",
            statement(json!({
                "Principal": {"AWS": READER_ACCOUNT},
                "Action": "apiportal:GetProduct",
            })),
        ),
        (
            "a statement whose Effect is neither Allow nor Deny",
            statement(json!({
                "Effect": "Permit",
                "Principal": {"AWS": READER_ACCOUNT},
                "Action": "apiportal:GetProduct",
            })),
        ),
        (
            "a statement naming no Action or NotAction",
            statement(json!({
                "Effect": "Allow",
                "Principal": {"AWS": READER_ACCOUNT},
            })),
        ),
        (
            "a statement naming no Principal, which a resource policy must",
            statement(json!({
                "Effect": "Allow",
                "Action": "apiportal:GetProduct",
            })),
        ),
        (
            "a policy version the language does not define",
            json!({
                "Version": "2026-04-30",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": READER_ACCOUNT},
                    "Action": "apiportal:GetProduct",
                }],
            })
            .to_string(),
        ),
    ]
}

/// The `policyDocument` a read reports, or the empty string when it reports none.
fn reported_document(answer: &Answer) -> &str {
    answer.string("policyDocument")
}

/// Assert a refusal's status, error code and message, naming the case.
fn assert_refused(case: &str, operation: &str, answer: &Answer, status: u16, message: &str) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: {operation} must answer {status}, got {} with {:?}",
        answer.status, answer.body
    );
    let expected_code = if status == 404 {
        "ResourceNotFoundException"
    } else {
        "BadRequestException"
    };
    assert_eq!(
        answer.error_code(),
        expected_code,
        "case {case:?}: {operation} must answer {expected_code}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: {operation} must answer {message:?}, got {:?}",
        answer.message()
    );
}

/// Every document the policy language admits is stored under the product the URI names
/// and read back as this service renders it, and a later put REPLACES it.
#[tokio::test]
async fn a_put_policy_is_read_back_and_replaced_by_the_next_put() {
    let emulator = Emulator::new();

    for Accepted {
        case,
        submitted,
        reported,
    } in accepted_documents()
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
            "case {case:?}: the read must report the service's rendering of the document \
             that was put, got {:?}",
            read.body
        );
        assert_eq!(
            read.string("productId"),
            product_id,
            "case {case:?}: the read must report the product it was asked for, got {:?}",
            read.body
        );

        // A put REPLACES the policy: the document the second call carries is the whole
        // policy afterwards, with nothing of the first one left in it.
        let replacement = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Deny",
                "Principal": {"AWS": "*"},
                "Action": "apiportal:GetProduct",
            }],
        })
        .to_string();
        let replaced = emulator
            .put_sharing_policy_document(&product_id, &replacement)
            .await;
        assert_eq!(
            replaced.status, 200,
            "case {case:?}: the replacing put must answer 200, got {} with {:?}",
            replaced.status, replaced.body
        );
        let read = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            reported_document(&read),
            replacement,
            "case {case:?}: the read must report the replacing document, got {:?}",
            read.body
        );

        // The same put repeated changes nothing: the operation is idempotent.
        assert_eq!(
            emulator
                .put_sharing_policy_document(&product_id, &replacement)
                .await
                .status,
            200,
            "case {case:?}: repeating the put must answer 200"
        );
        let read = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            reported_document(&read),
            replacement,
            "case {case:?}: repeating the put must leave the same document stored, got {:?}",
            read.body
        );
    }
}

/// A document the policy language rejects is refused, and the policy the product already
/// carried is still the one a read reports.
#[tokio::test]
async fn a_malformed_document_is_refused_and_the_stored_policy_is_kept() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;
    let fixture = accepted_documents()
        .into_iter()
        .next()
        .expect("the accepted table carries at least one document");
    let stored = fixture.reported;
    assert_eq!(
        emulator
            .put_sharing_policy_document(&product_id, &fixture.submitted)
            .await
            .status,
        200,
        "the fixture policy must be stored"
    );

    for (case, document) in refused_documents() {
        let refused = emulator
            .put_sharing_policy_document(&product_id, &document)
            .await;
        assert_refused(
            case,
            "PutProductSharingPolicy",
            &refused,
            400,
            INVALID_POLICY,
        );

        let read = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            reported_document(&read),
            stored,
            "case {case:?}: a refused put must leave the stored policy untouched, got {:?}",
            read.body
        );
    }
}

/// Ids `ProductId`'s pattern and length admit, none of them a product the store holds:
/// both published length bounds, digits only, one shaped like a minted id, and
/// `released`, the id the store held and gave back.
///
/// The bounds are `ProductId`'s own, 10..30 with pattern `^[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="ProductId")`), so every row reaches the handler
/// rather than the boundary validator.
fn unknown_product_ids(released: &str) -> Vec<(&'static str, String)> {
    vec![
        ("the shortest id the bound admits", "aaaaaaaaaa".to_string()),
        ("the longest id the bound admits", "z".repeat(30)),
        ("an id of digits only", "0123456789".to_string()),
        ("an id shaped like a minted one", "p0000ffffe".to_string()),
        ("an id the store held and released", released.to_string()),
    ]
}

/// Deleting the policy leaves the product unshared: the read that reported the document
/// refuses the sub-resource again, the product the policy hung under is untouched, and a
/// later put shares the product afresh with a policy carrying nothing of the removed one.
#[tokio::test]
async fn a_deleted_policy_leaves_the_product_unshared_and_the_product_intact() {
    let emulator = Emulator::new();

    // The rows span what a stored policy can be: every document form the language
    // admits, and — every other row — a policy carrying tags of its own, so the delete
    // is proved to take the whole sub-resource rather than only its document.
    for (
        index,
        Accepted {
            case,
            submitted,
            reported,
        },
    ) in accepted_documents().into_iter().enumerate()
    {
        let created = emulator
            .create_product(&json!({"displayName": case, "tags": {"team": "payments"}}))
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateProduct must answer 201, got {} with {:?}",
            created.status, created.body
        );
        let product_id = created.string("productId").to_string();

        let mut request = json!({"policyDocument": submitted});
        let policy_tags = index % 2 == 0;
        if policy_tags {
            request["tags"] = json!({"tier": "gold"});
        }
        assert_eq!(
            emulator
                .put_product_sharing_policy(&product_id, &request)
                .await
                .status,
            200,
            "case {case:?}: the fixture policy must be stored"
        );
        assert_eq!(
            reported_document(&emulator.get_product_sharing_policy(&product_id).await),
            reported,
            "case {case:?}: the fixture policy must be readable before the delete"
        );

        let deleted = emulator.delete_product_sharing_policy(&product_id).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: DeleteProductSharingPolicy must answer 204, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_refused(
            case,
            "GetProductSharingPolicy after the delete",
            &emulator.get_product_sharing_policy(&product_id).await,
            404,
            SHARING_POLICY_NOT_FOUND,
        );

        // The operation is `@idempotent`: a product that carries no policy is already
        // unshared, so removing one again answers the same and still reports none.
        let again = emulator.delete_product_sharing_policy(&product_id).await;
        assert_eq!(
            again.status, 204,
            "case {case:?}: repeating the delete must answer 204, got {} with {:?}",
            again.status, again.body
        );
        assert_refused(
            case,
            "GetProductSharingPolicy after the repeated delete",
            &emulator.get_product_sharing_policy(&product_id).await,
            404,
            SHARING_POLICY_NOT_FOUND,
        );

        // Only the sub-resource went: the product is still there and still carries its
        // own tags, which are not the policy's.
        let product = emulator.get_product(&product_id).await;
        assert_eq!(
            (product.status, &product.body["tags"]),
            (200, &json!({"team": "payments"})),
            "case {case:?}: the product itself must be untouched, got {} with {:?}",
            product.status,
            product.body
        );

        // A put after the delete shares the product afresh: the policy it stores carries
        // the document this put supplied and none of the removed policy's tags.
        assert_eq!(
            emulator
                .put_sharing_policy_document(&product_id, &submitted)
                .await
                .status,
            200,
            "case {case:?}: a put after the delete must answer 200"
        );
        let reshared = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            reported_document(&reshared),
            reported,
            "case {case:?}: the re-shared policy must report the document just put, got {:?}",
            reshared.body
        );
        assert_eq!(
            reshared.body["tags"],
            json!({}),
            "case {case:?}: the removed policy's tags must not come back, got {:?}",
            reshared.body
        );
    }
}

/// A delete addressing a product the service does not hold names the PRODUCT as missing,
/// and writes nothing: the sub-resource it would have removed is under a product that is
/// not there.
#[tokio::test]
async fn deleting_a_policy_of_a_product_the_store_does_not_hold_names_the_product() {
    let emulator = Emulator::new();
    let document = json!({
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": READER_ACCOUNT},
            "Action": "apiportal:GetProduct",
        }],
    })
    .to_string();

    // One product the store does hold and shares, so the refusals below are the only
    // thing that differs from a call that succeeds.
    let shared = emulator.product_with_name("Shared").await;
    assert_eq!(
        emulator
            .put_sharing_policy_document(&shared, &document)
            .await
            .status,
        200,
        "the fixture policy must be stored"
    );

    let released = emulator.product_with_name("Released").await;
    assert_eq!(
        emulator.delete_product(&released).await.status,
        204,
        "the fixture product must delete"
    );

    for (case, product_id) in unknown_product_ids(&released) {
        assert_refused(
            case,
            "DeleteProductSharingPolicy",
            &emulator.delete_product_sharing_policy(&product_id).await,
            404,
            PRODUCT_NOT_FOUND,
        );
    }

    // None of those refusals touched the policy the store does hold.
    let read = emulator.get_product_sharing_policy(&shared).await;
    assert_eq!(
        reported_document(&read),
        document,
        "the stored policy must survive every refused delete, got {:?}",
        read.body
    );
}

/// A product the service does not hold, and a product carrying no policy, are two
/// different missing resources — and a product that is deleted takes its policy with it.
#[tokio::test]
async fn a_missing_product_and_a_missing_policy_are_told_apart() {
    let emulator = Emulator::new();
    let document = json!({
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": READER_ACCOUNT},
            "Action": "apiportal:GetProduct",
        }],
    })
    .to_string();

    // A product with no policy: the product is there, the sub-resource is not.
    let fresh = emulator.product_with_name("No policy yet").await;
    assert_refused(
        "a product that was never shared",
        "GetProductSharingPolicy",
        &emulator.get_product_sharing_policy(&fresh).await,
        404,
        SHARING_POLICY_NOT_FOUND,
    );

    // A product whose policy was stored and whose product was then deleted: the policy
    // is a sub-resource, so it is gone with the product rather than left behind.
    let deleted = emulator.product_with_name("Gone").await;
    assert_eq!(
        emulator
            .put_sharing_policy_document(&deleted, &document)
            .await
            .status,
        200,
        "the fixture policy must be stored"
    );
    assert_eq!(
        emulator.delete_product(&deleted).await.status,
        204,
        "the fixture product must delete"
    );

    // Ids `ProductId`'s pattern and length admit, none of them a product the store holds.
    for (case, product_id) in unknown_product_ids(&deleted) {
        assert_refused(
            case,
            "PutProductSharingPolicy",
            &emulator
                .put_sharing_policy_document(&product_id, &document)
                .await,
            404,
            PRODUCT_NOT_FOUND,
        );
        assert_refused(
            case,
            "GetProductSharingPolicy",
            &emulator.get_product_sharing_policy(&product_id).await,
            404,
            PRODUCT_NOT_FOUND,
        );
    }

    // The refusals wrote nothing: the product that does hold no policy still holds none.
    assert_refused(
        "a product that was never shared, after the refusals",
        "GetProductSharingPolicy",
        &emulator.get_product_sharing_policy(&fresh).await,
        404,
        SHARING_POLICY_NOT_FOUND,
    );
}

/// `tags` a put supplies are added or updated on the policy, and a key a later put does
/// not name keeps the value the policy already carried.
#[tokio::test]
async fn policy_tags_are_added_and_updated_by_each_put() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Tagged policy").await;
    let document = |effect: &str| {
        json!({
            "Statement": [{
                "Effect": effect,
                "Principal": {"AWS": READER_ACCOUNT},
                "Action": "apiportal:GetProduct",
            }],
        })
        .to_string()
    };

    // Each row is one put: the tags it supplies, and every tag the policy carries after
    // it. A key a put names takes the put's value; one it does not name keeps its own.
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "the first put, carrying two tags",
            json!({"policyDocument": document("Allow"), "tags": {"team": "payments", "tier": "gold"}}),
            json!({"team": "payments", "tier": "gold"}),
        ),
        (
            "a put naming one new key and overwriting one",
            json!({"policyDocument": document("Deny"), "tags": {"tier": "silver", "owner": "api"}}),
            json!({"team": "payments", "tier": "silver", "owner": "api"}),
        ),
        (
            "a put carrying no tags at all",
            json!({"policyDocument": document("Allow")}),
            json!({"team": "payments", "tier": "silver", "owner": "api"}),
        ),
    ];

    for (case, request, expected_tags) in rows {
        let expected_document = request["policyDocument"]
            .as_str()
            .expect("every row carries a document")
            .to_string();
        let put = emulator
            .put_product_sharing_policy(&product_id, &request)
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: PutProductSharingPolicy must answer 200, got {} with {:?}",
            put.status, put.body
        );

        let read = emulator.get_product_sharing_policy(&product_id).await;
        assert_eq!(
            reported_document(&read),
            expected_document,
            "case {case:?}: the read must report the document this put carried, got {:?}",
            read.body
        );
        assert_eq!(
            read.body["tags"], expected_tags,
            "case {case:?}: the read must report the merged tags, got {:?}",
            read.body
        );
    }

    // A policy the service never gave tags reports the EMPTY map: a read reports the tag
    // set the resource holds, so "no tags" is a reported value rather than a missing one.
    let untagged = emulator.product_with_name("Untagged policy").await;
    assert_eq!(
        emulator
            .put_sharing_policy_document(&untagged, &document("Allow"))
            .await
            .status,
        200,
        "the fixture policy must be stored"
    );
    let read = emulator.get_product_sharing_policy(&untagged).await;
    assert_eq!(
        read.body["tags"],
        json!({}),
        "a policy carrying no tags must report an empty tags map, got {:?}",
        read.body
    );
}
