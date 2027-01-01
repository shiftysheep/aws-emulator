// SPDX-License-Identifier: CC0-1.0

//! What ONE REQUEST answers a policy's `Condition` block with: the condition keys Amazon S3
//! publishes for the members, the presentation and the addressed resources of the call being
//! served.
//!
//! The rule under test: a statement's `Condition` is decided against the request context, and
//! that context carries a value for every key S3 publishes that the request itself answers —
//! how the credential travelled (`s3:authType`), the version the call addressed
//! (`s3:VersionId`), the tag set a write asks the object to carry
//! (`s3:RequestObjectTagKeys`, `s3:RequestObjectTag/<key>`), the conditional-write
//! precondition each entry of a batch carries (`s3:if-match`) and the tags of the bucket
//! addressed while ABAC is enabled on it (`s3:BucketTag/<key>` beside the global
//! `aws:ResourceTag/<key>`). Every such key is PUBLISHED beside the context, so a request
//! that carries no value for one is decided on that absence rather than leaving the clause
//! unknown: an `Allow` whose clause cannot be decided grants nothing, and a `Deny` whose
//! clause demonstrably does not hold refuses nothing.
//!
//! Every assertion drives real HTTP requests through the router, so what is pinned is the
//! wire behaviour a client sees: the status, the error code, the refusal sentence and what
//! the store holds afterwards. The documents are installed with `PutBucketPolicy`, the tags
//! with `PutBucketTagging`, the ABAC status with `PutBucketAbac` — nothing reaches into a
//! store to plant a decision.
//!
//! The tables span what the rule generalises over rather than one recorded call: the
//! PRESENTATION the credential travelled in, the VERSION a read names, the tag keys and
//! values a write states, which entry of a batch carries a precondition, which of the two tag
//! families a clause is written in, the bucket's ABAC status, and the OPERATOR the clause
//! compares with (the plain comparison, its negated spelling and the existence operator).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{elements_of, put_bucket_policy, router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_versioning::set_versioning;
use super::presigned_object_reads::fetch_presigned;

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The code S3 answers an authorization refusal with, and the status it carries (Amazon S3
/// "Error responses": `AccessDenied`, HTTP 403).
const ACCESS_DENIED: &str = "AccessDenied";

/// The clause IAM publishes for a request a RESOURCE-based document explicitly denies, which
/// is what every refusal in this suite is reached by.
const RESOURCE_DENY: &str = "with an explicit deny in a resource-based policy";

/// The bytes the fixtures hold. A condition decides who may reach an object, not what is in
/// it, so one payload serves most rows.
const BODY: &[u8] = b"condition-key-context-subject";

/// The header a write reports the version it minted in.
const VERSION_ID_HEADER: &str = "x-amz-version-id";

/// The versioning state that makes every write mint a version id of its own
/// (`PutBucketVersioning`: "Enabled—Enables versioning for the objects in the bucket").
const VERSIONING_ENABLED: &str = "Enabled";

/// The two values `BucketAbacStatus` publishes
/// (`smithy_query(query="shape",shape="BucketAbacStatus")`).
const ABAC_ENABLED: &str = "Enabled";
const ABAC_DISABLED: &str = "Disabled";

/// A bucket policy carrying exactly one `Deny` statement: over `actions`, about `resources`,
/// naming every principal, under `condition`.
fn deny_policy(actions: &[&str], resources: &[String], condition: serde_json::Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": actions,
            "Resource": resources,
            "Condition": condition,
        }],
    })
    .to_string()
}

/// The ARN of a general purpose bucket — S3's own form, which carries neither a Region nor an
/// account.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The ARN of one object of that bucket.
fn object_arn(bucket: &str, key: &str) -> String {
    format!("arn:aws:s3:::{bucket}/{key}")
}

/// Install `policy` on `bucket`, failing the test when S3 did not take it — a document this
/// service refuses would make every row below pass for the wrong reason.
async fn install(router: &MultiServiceRouter, case: &str, bucket: &str, policy: &str) {
    let answer = put_bucket_policy(router, bucket, policy).await;
    assert_eq!(
        answer.status,
        204,
        "case {case:?}: the bucket policy must be stored, got {} with body {:?}",
        answer.status,
        text(&answer)
    );
}

/// Assert `answer` is the authorization refusal, in S3's own envelope: HTTP 403, the
/// `AccessDenied` code, and the sentence naming the action, the resource and the document that
/// denied.
fn assert_denied(case: &str, answer: &Answer, action: &str, resource: &str) {
    let body = text(answer).replace("&quot;", "\"");
    assert_eq!(
        answer.status, 403,
        "case {case:?}: expected HTTP 403, got {} with body {body:?}",
        answer.status
    );
    assert!(
        body.contains(ACCESS_DENIED),
        "case {case:?}: expected the {ACCESS_DENIED} code, got {body:?}"
    );
    let sentence =
        format!("is not authorized to perform: {action} on resource: \"{resource}\" {RESOURCE_DENY}");
    assert!(
        body.contains(&sentence),
        "case {case:?}: expected the refusal to read {sentence:?}, got {body:?}"
    );
}

/// Assert `answer` is a served call: the status the operation answers success with.
fn assert_served(case: &str, answer: &Answer, expected_status: u16) {
    assert_eq!(
        answer.status,
        expected_status,
        "case {case:?}: expected the call to be served with HTTP {expected_status}, got {} with \
         body {:?}",
        answer.status,
        text(answer)
    );
}

// ---------------------------------------------------------------------------
// RULE: `s3:authType` carries HOW the request presented its credential, so a clause over it
// is decided by the presentation and by nothing else.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_auth_type_condition_key_decides_by_how_the_credential_travelled() {
    let name = "condition-auth-type";
    let key = "read.txt";
    let router = router();
    bucket(&router, name).await;
    let stored = put_object(&router, name, key, BODY, &[]).await;
    assert_served("the fixture write", &stored, 200);

    // (case, the condition the deny is written under, whether the header-signed read is
    // served, whether the presigned read is served) — the rows differ along WHICH presentation
    // the clause names and which operator compares it, including the existence operator, which
    // is about the key's presence rather than its value.
    let rows: [(&str, serde_json::Value, bool, bool); 5] = [
        (
            "a deny of query-string-signed reads",
            json!({"StringEquals": {"s3:authType": "REST-QUERY-STRING"}}),
            true,
            false,
        ),
        (
            "a deny of header-signed reads",
            json!({"StringEquals": {"s3:authType": "REST-HEADER"}}),
            false,
            true,
        ),
        (
            "a deny of the browser-form presentation, which neither read uses",
            json!({"StringEquals": {"s3:authType": "POST"}}),
            true,
            true,
        ),
        (
            "a deny of everything but the header presentation",
            json!({"StringNotEquals": {"s3:authType": "REST-HEADER"}}),
            true,
            false,
        ),
        (
            "a deny of every read presenting a credential at all",
            json!({"Null": {"s3:authType": "false"}}),
            false,
            false,
        ),
    ];
    for (case, condition, header_served, presigned_served) in rows {
        install(
            &router,
            case,
            name,
            &deny_policy(
                &["s3:GetObject"],
                &[format!("{}/*", bucket_arn(name))],
                condition,
            ),
        )
        .await;

        let signed = get_object(&router, name, key, "", &[]).await;
        match header_served {
            true => assert_served(&format!("{case}: the header-signed read"), &signed, 200),
            false => assert_denied(
                &format!("{case}: the header-signed read"),
                &signed,
                "s3:GetObject",
                &object_arn(name, key),
            ),
        }

        let presigned = fetch_presigned(&router, &format!("/{name}/{key}")).await;
        match presigned_served {
            true => assert_served(&format!("{case}: the presigned read"), &presigned, 200),
            false => assert_denied(
                &format!("{case}: the presigned read"),
                &presigned,
                "s3:GetObject",
                &object_arn(name, key),
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: `s3:VersionId` carries the version the call ADDRESSED, so a clause over it fences off
// exactly that version and a call naming no version carries no value for the key.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_version_id_condition_key_decides_by_the_version_the_request_addressed() {
    let name = "condition-version-id";
    let key = "terms.txt";
    let router = router();
    bucket(&router, name).await;
    set_versioning(&router, name, VERSIONING_ENABLED).await;
    let first = put_object(&router, name, key, b"draft terms", &[]).await;
    assert_served("the first write", &first, 200);
    let second = put_object(&router, name, key, b"final terms", &[]).await;
    assert_served("the second write", &second, 200);
    let version_of = |answer: &Answer| {
        answer
            .headers
            .get(VERSION_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .unwrap_or_else(|| panic!("a versioned write must report {VERSION_ID_HEADER}"))
    };
    let (draft, final_version) = (version_of(&first), version_of(&second));

    // One document over BOTH read actions, so what distinguishes the rows is the condition key
    // alone rather than which permission the read asks for.
    install(
        &router,
        "the version-scoped deny",
        name,
        &deny_policy(
            &["s3:GetObject", "s3:GetObjectVersion"],
            &[format!("{}/*", bucket_arn(name))],
            json!({"StringEquals": {"s3:VersionId": draft.clone()}}),
        ),
    )
    .await;

    // (case, the version the read names, whether it is served)
    let rows: [(&str, Option<&str>, bool); 3] = [
        ("the denied version", Some(draft.as_str()), false),
        ("the other version", Some(final_version.as_str()), true),
        ("a read naming no version at all", None, true),
    ];
    for (case, version, served) in rows {
        let query = version.map(|id| format!("?versionId={id}")).unwrap_or_default();
        let read = get_object(&router, name, key, &query, &[]).await;
        let action = match version {
            Some(_) => "s3:GetObjectVersion",
            None => "s3:GetObject",
        };
        match served {
            true => assert_served(case, &read, 200),
            false => assert_denied(case, &read, action, &object_arn(name, key)),
        }
    }

    // The same key under the NEGATED comparison fences off every OTHER version, which is the
    // other half of the rule: the clause is decided for each version the read names.
    install(
        &router,
        "the deny of every other version",
        name,
        &deny_policy(
            &["s3:GetObject", "s3:GetObjectVersion"],
            &[format!("{}/*", bucket_arn(name))],
            json!({"StringNotEquals": {"s3:VersionId": draft.clone()}}),
        ),
    )
    .await;
    let pinned = get_object(&router, name, key, &format!("?versionId={draft}"), &[]).await;
    assert_served("the named version under the negated deny", &pinned, 200);
    let other = get_object(
        &router,
        name,
        key,
        &format!("?versionId={final_version}"),
        &[],
    )
    .await;
    assert_denied(
        "another version under the negated deny",
        &other,
        "s3:GetObjectVersion",
        &object_arn(name, key),
    );
}

// ---------------------------------------------------------------------------
// RULE: the request-object-tag keys carry the tag set a write ASKS the object to carry — the
// keys under the set qualifiers IAM decides a multi-valued key with, and each tag's value
// under the family named after its key.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_request_object_tag_keys_decide_by_the_tag_set_a_write_asks_for() {
    let name = "condition-request-tags";
    let router = router();
    bucket(&router, name).await;

    install(
        &router,
        "the tag-key deny",
        name,
        &deny_policy(
            &["s3:PutObject"],
            &[format!("{}/*", bucket_arn(name))],
            json!({
                "ForAnyValue:StringNotEquals": {
                    "s3:RequestObjectTagKeys": ["stage", "owner"],
                },
            }),
        ),
    )
    .await;

    // (case, the `x-amz-tagging` the write states, whether it is accepted) — the rows differ
    // along how many keys the write states, whether each is one the clause lists, and whether
    // the write states a tag set at all, which is IAM's empty-set reading of `ForAnyValue:`.
    let rows: [(&str, Option<&str>, bool); 5] = [
        ("a write stating no tag set", None, true),
        ("a write stating one listed key", Some("stage=held"), true),
        (
            "a write stating both listed keys",
            Some("stage=held&owner=data"),
            true,
        ),
        ("a write stating an unlisted key", Some("project=atlas"), false),
        (
            "a write stating a listed key beside an unlisted one",
            Some("stage=held&project=atlas"),
            false,
        ),
    ];
    for (index, (case, tagging, accepted)) in rows.into_iter().enumerate() {
        let key = format!("tag-keys-{index}.txt");
        let headers: Vec<(&str, &str)> = tagging
            .map(|value| vec![("x-amz-tagging", value)])
            .unwrap_or_default();
        let written = put_object(&router, name, &key, BODY, &headers).await;
        match accepted {
            true => assert_served(case, &written, 200),
            false => assert_denied(case, &written, "s3:PutObject", &object_arn(name, &key)),
        }
        // What the store holds afterwards is the other half of a refusal: nothing is written
        // by a refused write.
        let read = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            read.status == 200,
            accepted,
            "case {case:?}: expected the object to be there={accepted}, got HTTP {}",
            read.status
        );
    }
}

#[tokio::test]
async fn the_request_object_tag_family_decides_by_the_value_a_write_states() {
    let name = "condition-request-tag-values";
    let router = router();
    bucket(&router, name).await;

    install(
        &router,
        "the tag-value deny",
        name,
        &deny_policy(
            &["s3:PutObject", "s3:PutObjectTagging"],
            &[format!("{}/*", bucket_arn(name))],
            json!({"StringEquals": {"s3:RequestObjectTag/stage": "held"}}),
        ),
    )
    .await;

    // (case, the `x-amz-tagging` the write states, whether it is accepted) — the rows differ
    // along the VALUE the write states for the key the clause names, which key carries it, and
    // whether the write states a tag set at all.
    let rows: [(&str, Option<&str>, bool); 4] = [
        ("a write stating the denied value", Some("stage=held"), false),
        ("a write stating another value", Some("stage=free"), true),
        (
            "a write stating the denied value under another key",
            Some("owner=held"),
            true,
        ),
        ("a write stating no tag set", None, true),
    ];
    for (index, (case, tagging, accepted)) in rows.into_iter().enumerate() {
        let key = format!("tag-values-{index}.txt");
        let headers: Vec<(&str, &str)> = tagging
            .map(|value| vec![("x-amz-tagging", value)])
            .unwrap_or_default();
        let written = put_object(&router, name, &key, BODY, &headers).await;
        match accepted {
            true => assert_served(case, &written, 200),
            false => assert_denied(case, &written, "s3:PutObject", &object_arn(name, &key)),
        }
    }

    // A tag set a request states as a DOCUMENT answers the same keys: `PutObjectTagging` asks
    // the object to carry exactly the set its payload names.
    let key = "tagged-later.txt";
    let written = put_object(&router, name, key, BODY, &[]).await;
    assert_served("the untagged fixture write", &written, 200);
    for (case, tag_value, accepted) in [
        ("a tagging call stating another value", "free", true),
        ("a tagging call stating the denied value", "held", false),
    ] {
        let document = format!(
            "<Tagging xmlns=\"{XMLNS}\"><TagSet><Tag><Key>stage</Key><Value>{tag_value}</Value>\
             </Tag></TagSet></Tagging>"
        );
        let answer = send(
            &router,
            "PUT",
            &format!("/{name}/{key}?tagging"),
            &[],
            &document,
        )
        .await;
        match accepted {
            true => assert_served(case, &answer, 200),
            false => assert_denied(
                case,
                &answer,
                "s3:PutObjectTagging",
                &object_arn(name, key),
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: each entry of a batch delete is judged on the precondition THAT entry carries, so
// `s3:if-match` is answered per entry and one batch can be part served and part refused.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_batch_delete_is_judged_per_entry_against_the_precondition_it_carries() {
    let name = "condition-batch-if-match";
    let router = router();
    bucket(&router, name).await;

    // Three keys, each with bytes of its own so no two share an entity tag.
    let keys = ["any.txt", "tagged.txt", "plain.txt"];
    let mut etags = Vec::new();
    for key in keys {
        let written = put_object(&router, name, key, format!("bytes of {key}").as_bytes(), &[]).await;
        assert_served("the fixture write", &written, 200);
        etags.push(
            written
                .headers
                .get("etag")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
                .unwrap_or_else(|| panic!("a write must report an ETag for {key:?}")),
        );
    }

    // A deny of every delete that carries NO precondition — the existence operator over the
    // key, which is the shape a policy making compare-and-delete mandatory is written in.
    install(
        &router,
        "the unconditional-delete deny",
        name,
        &deny_policy(
            &["s3:DeleteObject"],
            &[format!("{}/*", bucket_arn(name))],
            json!({"Null": {"s3:if-match": "true"}}),
        ),
    )
    .await;

    // The batch names the three keys: two carrying the entity tag their object holds, one
    // carrying none, with the unconditional entry BETWEEN them so the partition cannot be the
    // order's doing.
    let entries = format!(
        "<Object><Key>{}</Key><ETag>{}</ETag></Object>\
         <Object><Key>{}</Key></Object>\
         <Object><Key>{}</Key><ETag>{}</ETag></Object>",
        keys[0], etags[0], keys[2], keys[1], etags[1]
    );
    let body = format!("<Delete xmlns=\"{XMLNS}\">{entries}</Delete>");
    let answer = send(&router, "POST", &format!("/{name}?delete"), &[], &body).await;
    assert_served("the batch delete", &answer, 200);
    let document = text(&answer);
    let deleted: Vec<String> = elements_of(&document, "Deleted")
        .iter()
        .filter_map(|entry| elements_of(entry, "Key").first().cloned())
        .collect();
    assert_eq!(
        deleted,
        vec![keys[0].to_string(), keys[1].to_string()],
        "case \"the conditional entries\": expected exactly the entries carrying a \
         precondition to be deleted, got {deleted:?} from {document}"
    );
    let errors: Vec<(String, String)> = elements_of(&document, "Error")
        .iter()
        .map(|entry| {
            let one = |element: &str| {
                elements_of(entry, element)
                    .first()
                    .cloned()
                    .unwrap_or_default()
            };
            (one("Key"), one("Code"))
        })
        .collect();
    assert_eq!(
        errors,
        vec![(keys[2].to_string(), ACCESS_DENIED.to_string())],
        "case \"the unconditional entry\": expected it to be the batch's only failure, got \
         {errors:?} from {document}"
    );
    // And what the bucket holds afterwards: the refused entry kept its object, the two served
    // entries took theirs away.
    for (case, key, present) in [
        ("the first conditional entry", keys[0], false),
        ("the second conditional entry", keys[1], false),
        ("the unconditional entry", keys[2], true),
    ] {
        let read = get_object(&router, name, key, "", &[]).await;
        assert_eq!(
            read.status == 200,
            present,
            "case {case:?}: expected the object to be there={present}, got HTTP {}",
            read.status
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: while ABAC is enabled on a bucket, that bucket's own tags answer both tag families, so
// a clause over either decides for the bucket the request addressed and for no other.
// ---------------------------------------------------------------------------

/// `PUT /<bucket>?tagging` — the tag set the decision is taken over. Stored BEFORE ABAC is
/// enabled, because a bucket under ABAC takes its tags through the tag-level operations
/// instead.
async fn tag_bucket(router: &MultiServiceRouter, case: &str, bucket: &str, key: &str, value: &str) {
    let document = format!(
        "<Tagging xmlns=\"{XMLNS}\"><TagSet><Tag><Key>{key}</Key><Value>{value}</Value></Tag>\
         </TagSet></Tagging>"
    );
    let answer = send(router, "PUT", &format!("/{bucket}?tagging"), &[], &document).await;
    assert_eq!(
        answer.status,
        204,
        "case {case:?}: the tag {key}={value} must be stored on {bucket:?}, got {} with body {:?}",
        answer.status,
        text(&answer)
    );
}

/// `PUT /<bucket>?abac` — the ABAC status the decision is taken under.
async fn set_abac(router: &MultiServiceRouter, case: &str, bucket: &str, status: &str) {
    let document =
        format!("<AbacStatus xmlns=\"{XMLNS}\"><Status>{status}</Status></AbacStatus>");
    let answer = send(router, "PUT", &format!("/{bucket}?abac"), &[], &document).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: PutBucketAbac {status:?} on {bucket:?} must be accepted, got {} with body \
         {:?}",
        answer.status,
        text(&answer)
    );
}

#[tokio::test]
async fn the_bucket_tag_condition_keys_decide_by_the_tags_of_the_bucket_addressed() {
    let router = router();
    let key = "reports/q1.json";

    // (case, the bucket, the tag it carries, its ABAC status) — two buckets tagged
    // differently, and a third carrying the fenced-off tag with ABAC off.
    let fixtures: [(&str, &str, &str); 3] = [
        ("the matching bucket", "condition-tag-held", ABAC_ENABLED),
        ("the differently tagged twin", "condition-tag-free", ABAC_ENABLED),
        ("a bucket outside ABAC", "condition-tag-outside", ABAC_DISABLED),
    ];
    let tag_of = |bucket: &str| match bucket {
        "condition-tag-free" => "free",
        _ => "held",
    };
    for (case, name, abac) in fixtures {
        bucket(&router, name).await;
        let stored = put_object(&router, name, key, BODY, &[]).await;
        assert_served(case, &stored, 200);
        tag_bucket(&router, case, name, "stage", tag_of(name)).await;
        set_abac(&router, case, name, abac).await;
    }

    // Rows: each tag family a bucket's tags are named in, crossed with the three buckets. The
    // clause is the SAME statement in every row but the family it names, so what differs is
    // which key the request answers.
    for family in ["s3:BucketTag/", "aws:ResourceTag/"] {
        for (label, name, abac) in fixtures {
            let case = format!("{label} under a clause over {family}stage");
            install(
                &router,
                &case,
                name,
                &deny_policy(
                    &["s3:GetObject"],
                    &[format!("{}/*", bucket_arn(name))],
                    json!({"StringEquals": {format!("{family}stage"): "held"}}),
                ),
            )
            .await;
            let read = get_object(&router, name, key, "", &[]).await;
            // The deny holds only for the bucket that carries the fenced-off tag AND answers
            // the family at all: a bucket outside ABAC answers neither key, which leaves the
            // clause undecided, and an undecided deny refuses nothing.
            match tag_of(name) == "held" && abac == ABAC_ENABLED {
                true => assert_denied(&case, &read, "s3:GetObject", &object_arn(name, key)),
                false => assert_served(&case, &read, 200),
            }
        }
    }
}
