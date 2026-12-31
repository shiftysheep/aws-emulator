// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a request earns when more than one rule could speak for it, and which CLASS
//! each of those refusals is — the three precedences a client branches on.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire behaviour — the status, the
//! `<Code>`, the `<Message>` and the envelope's own members — rather than any handler's
//! internals.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! 1. **A listing's PAGE BOUND is judged before every other parameter of the same request, and
//!    text that states no integer at all is `InvalidArgument` naming the parameter.** The bound
//!    is an integer query parameter (`smithy_query(query="operation",
//!    operation="ListObjects,ListObjectsV2,ListObjectVersions,ListMultipartUploads,ListParts")`
//!    reports `MaxKeys: {httpQuery: "max-keys"}`, `MaxUploads: {httpQuery: "max-uploads"}` and
//!    `MaxParts: {httpQuery: "max-parts"}`), so text outside that lexical space states no count:
//!    S3 answers HTTP 400 `InvalidArgument` with the sentence that names the parameter and the
//!    rule the text broke, and the `<ArgumentName>` / `<ArgumentValue>` pair naming the
//!    parameter and the value as the request stated it. A request that ALSO carries an
//!    `encoding-type` naming no encoding method is refused for the page bound just the same.
//!    The value is read the way the HTTP query binding reads one — percent-decoded, with `+`
//!    standing for the space it encodes — so the two spellings of a space are one value.
//! 2. **A `DefaultRetention` that VALIDATES and configures nothing is a semantic refusal, not a
//!    schema one.** "You can specify: a default retention period, by using `Days` or `Years` … a
//!    default event hold duration, by using `DefaultEventHold` … You can set one or both"
//!    (`ObjectLockRule$DefaultRetention`): a container naming neither names no setting, which is
//!    HTTP 400 `InvalidRequest` under the sentence that states the rule — where a document the
//!    published schema does not accept (a period with no mode to run in, a period in both units
//!    at once) stays `MalformedXML`.
//! 3. **A bucket whose Object Ownership setting disables ACLs answers for the BUCKET before the
//!    ACL the request names is judged at all.** "Requests to set ACLs or update ACLs fail and
//!    return the AccessControlListNotSupported error code" (`PutBucketAcl`'s own documentation),
//!    so a canned value outside the set the surface accepts — which such a bucket would never
//!    have taken anyway — is answered `AccessControlListNotSupported` there, while the bucket
//!    that DOES take ACLs is the one that reports the value.

use service_com_amazonaws_s3_amazons3::state::{
    ACL_NOT_SUPPORTED_CODE, ACL_NOT_SUPPORTED_MESSAGE, INVALID_ARGUMENT_CODE,
    INVALID_REQUEST_CODE, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_ownership_controls::put_ownership_controls;
use super::object_and_tagging_roundtrip::{put_object, text};

/// The sentence S3 states for an integer argument whose text is no integer: fixed text naming
/// the WIRE parameter the value arrived on and the rule it broke, spelled out here rather than
/// read from the service's own constants so this suite pins the wire sentence.
fn not_an_integer_message(parameter: &str) -> String {
    format!("Provided {parameter} not an integer or within integer range")
}

/// The sentence S3 refuses a `DefaultRetention` that configures nothing with — fixed text, with
/// nothing of the request in it, spelled out here for the same reason.
const DEFAULT_RETENTION_WITHOUT_A_SETTING: &str =
    "DefaultRetention must specify a fixed retention (Days or Years) or a DefaultEventHold.";

/// The `encoding-type` value every page-bound row pairs its bound with: a value outside the one
/// the model's `EncodingType` enum declares, which is itself refused where nothing else is
/// wrong with the request.
const UNREADABLE_ENCODING_TYPE: &str = "bogus";

/// One page-bound row: the case, the text the parameter carries as the URI spells it, and the
/// value the refusal must echo — the two differing wherever the spelling encodes a character.
type BoundRow = (&'static str, &'static str, &'static str);

/// The texts a page bound can be stated with that state no count at all.
///
/// The rows differ along WHAT the text is (a word, a decimal, a figure in exponent form, a digit
/// behind a space) and along HOW the request spells it (verbatim, the `+` a form-urlencoded
/// query writes a space as, and the percent escape of the same space) — the two spellings of one
/// value, which the refusal echoes identically because the binding reads them identically.
const BOUND_ROWS: &[BoundRow] = &[
    ("a word", "many", "many"),
    ("a decimal", "1.5", "1.5"),
    ("a figure in exponent form", "1e3", "1e3"),
    ("a space written as a plus", "+1", " 1"),
    ("a space written as an escape", "%201", " 1"),
    ("a digit behind a trailing space", "1%20", "1 "),
];

/// The listings a page bound is judged on, as `(case, the URI the listing is addressed by, the
/// parameter it binds the bound from)`.
fn page_bound_listings(bucket: &str) -> Vec<(&'static str, String, &'static str)> {
    vec![
        (
            "ListObjectsV2",
            format!("/{bucket}?list-type=2"),
            "max-keys",
        ),
        ("ListObjects", format!("/{bucket}"), "max-keys"),
        (
            "ListObjectVersions",
            format!("/{bucket}?versions"),
            "max-keys",
        ),
        (
            "ListMultipartUploads",
            format!("/{bucket}?uploads"),
            "max-uploads",
        ),
    ]
}

/// `GET <uri>&<parameter>=<value>` through the shared harness — the listing a row drives, with
/// its page bound stated exactly as the row spells it.
async fn listing(
    router: &MultiServiceRouter,
    uri: &str,
    parameters: &[(&str, &str)],
) -> Answer {
    let mut addressed = uri.to_string();
    for (name, value) in parameters {
        addressed.push(if addressed.contains('?') { '&' } else { '?' });
        addressed.push_str(&format!("{name}={value}"));
    }
    send(router, "GET", &addressed, &[], "").await
}

/// Assert `answer` is the refusal S3 answers a page bound stating no count with, naming
/// `parameter` and echoing `value`.
fn assert_refused_bound(answer: &Answer, case: &str, parameter: &str, value: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT_CODE,
        "case {case:?}: expected the code {INVALID_ARGUMENT_CODE:?}, got {:?} with body {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        not_an_integer_message(parameter),
        "case {case:?}: expected the sentence naming {parameter}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        Some(parameter),
        "case {case:?}: the refusal names the parameter, got {:?}",
        answer.element("ArgumentName")
    );
    assert_eq!(
        answer.element("ArgumentValue").as_deref(),
        Some(value),
        "case {case:?}: the refusal echoes the value the binding read, got {:?}",
        answer.element("ArgumentValue")
    );
}

/// RULE 1: a page bound that states no count is refused for the page bound, naming the parameter
/// and echoing the value — on every listing that binds one, and whether or not the same request
/// also carries an `encoding-type` naming no encoding method.
#[tokio::test]
async fn a_page_bound_that_states_no_count_is_refused_before_every_other_parameter() {
    let router = router();
    let bucket = "page-bound-precedence";
    let created = create_bucket(&router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket the listings address must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );

    for (operation, uri, parameter) in page_bound_listings(bucket) {
        for (row, spelled, echoed) in BOUND_ROWS {
            // The bound alone: the listing answers it for itself.
            let case = format!("{operation}: {row} alone");
            let answer = listing(&router, &uri, &[(parameter, spelled)]).await;
            assert_refused_bound(&answer, &case, parameter, echoed);

            // And the bound BESIDE an encoding method that names none: the page bound is still
            // what the refusal names, so a caller fixing what it names gets past it.
            let case = format!("{operation}: {row} beside an unreadable encoding-type");
            let answer = listing(
                &router,
                &uri,
                &[
                    (parameter, spelled),
                    ("encoding-type", UNREADABLE_ENCODING_TYPE),
                ],
            )
            .await;
            assert_refused_bound(&answer, &case, parameter, echoed);
        }

        // The control: with a bound the parameter CAN state, the same request is refused for the
        // encoding method instead — which is what says the rows above are about the order and
        // not about one parameter always winning.
        let case = format!("{operation}: a readable bound beside an unreadable encoding-type");
        let answer = listing(
            &router,
            &uri,
            &[
                (parameter, "1"),
                ("encoding-type", UNREADABLE_ENCODING_TYPE),
            ],
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, INVALID_ARGUMENT_CODE.to_string()),
            "case {case:?}: expected the encoding method's own refusal, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_message(),
            "Invalid Encoding Method specified in Request",
            "case {case:?}: expected the encoding method's sentence, got {:?}",
            answer.error_message()
        );

        // And with both stated readably, the listing is served.
        let case = format!("{operation}: a readable bound and a published encoding-type");
        let answer = listing(
            &router,
            &uri,
            &[(parameter, "1"), ("encoding-type", "url")],
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the listing to be served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
    }
}

/// The `ObjectLockConfiguration` payload stating `rule` — the configuration a row puts.
fn object_lock_configuration(rule: &str) -> String {
    format!(
        "<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled>{rule}\
         </ObjectLockConfiguration>"
    )
}

/// RULE 2: a `DefaultRetention` that validates and configures nothing is the semantic refusal,
/// while a document the published schema does not accept stays the schema one.
#[tokio::test]
async fn a_default_retention_that_configures_nothing_is_refused_for_what_it_states() {
    let router = router();
    let bucket = "default-retention-classes";
    let created = create_bucket(&router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
    let versioned = send(
        &router,
        "PUT",
        &format!("/{bucket}?versioning"),
        &[],
        "<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>",
    )
    .await;
    assert_eq!(
        versioned.status, 200,
        "Object Lock works only in versioned buckets, got {} with body {:?}",
        versioned.status,
        text(&versioned)
    );

    // (case, the `Rule` the put states, the code and the sentence it earns). The rows span the
    // two classes: a container that VALIDATES and names no setting — in each of the shapes that
    // can — and the documents the published schema does not accept.
    let rows: [(&str, &str, &str, &str); 6] = [
        (
            "a mode with neither a period nor a default event hold",
            "<Rule><DefaultRetention><Mode>GOVERNANCE</Mode></DefaultRetention></Rule>",
            INVALID_REQUEST_CODE,
            DEFAULT_RETENTION_WITHOUT_A_SETTING,
        ),
        (
            "the other published mode, the same way",
            "<Rule><DefaultRetention><Mode>COMPLIANCE</Mode></DefaultRetention></Rule>",
            INVALID_REQUEST_CODE,
            DEFAULT_RETENTION_WITHOUT_A_SETTING,
        ),
        (
            "a container naming nothing at all",
            "<Rule><DefaultRetention></DefaultRetention></Rule>",
            INVALID_REQUEST_CODE,
            DEFAULT_RETENTION_WITHOUT_A_SETTING,
        ),
        (
            "a period with no mode to run in",
            "<Rule><DefaultRetention><Days>30</Days></DefaultRetention></Rule>",
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE,
        ),
        (
            "a period stated in both units at once",
            "<Rule><DefaultRetention><Mode>GOVERNANCE</Mode><Days>30</Days><Years>1</Years>\
             </DefaultRetention></Rule>",
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE,
        ),
        (
            "a rule carrying no container at all",
            "<Rule></Rule>",
            MALFORMED_XML_CODE,
            MALFORMED_XML_MESSAGE,
        ),
    ];

    for (case, rule, code, message) in rows {
        let answer = send(
            &router,
            "PUT",
            &format!("/{bucket}?object-lock"),
            &[],
            &object_lock_configuration(rule),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            code,
            "case {case:?}: expected the code {code:?}, got {:?} with body {:?}",
            answer.error_code(),
            text(&answer)
        );
        assert_eq!(
            answer.error_message(),
            message,
            "case {case:?}: expected the sentence {message:?}, got {:?}",
            answer.error_message()
        );
        // Nothing was configured: a refused put leaves the bucket carrying no Object Lock
        // configuration at all.
        let read = send(&router, "GET", &format!("/{bucket}?object-lock"), &[], "").await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused put must configure nothing, got {} with body {:?}",
            read.status,
            text(&read)
        );
    }

    // The control: a container that DOES configure something is served, so the rows above are
    // about what the container states and not about the put failing either way.
    let accepted = send(
        &router,
        "PUT",
        &format!("/{bucket}?object-lock"),
        &[],
        &object_lock_configuration(
            "<Rule><DefaultRetention><Mode>GOVERNANCE</Mode><Days>30</Days></DefaultRetention>\
             </Rule>",
        ),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "a rule naming a mode and its period must be served, got {} with body {:?}",
        accepted.status,
        text(&accepted)
    );
}

/// The key the object-ACL rows address.
const ACL_KEY: &str = "acl-precedence/subject.bin";

/// RULE 3: on a bucket that takes no ACLs, every request to SET one — the canned values the
/// surface accepts and the ones it does not alike — is refused for the bucket's posture; on a
/// bucket that takes them, the value itself is what the refusal reports.
#[tokio::test]
async fn a_bucket_that_takes_no_acls_answers_for_the_bucket_before_the_canned_value() {
    let router = router();
    // The two postures: the enforced default ("by default, `ObjectOwnership` is set to
    // `BucketOwnerEnforced` and ACLs are disabled", `ObjectOwnership`'s own documentation), and
    // a bucket whose ownership setting leaves ACLs in force.
    for (bucket, ownership) in [
        ("acl-posture-disabled", None),
        ("acl-posture-enabled", Some("ObjectWriter")),
    ] {
        let created = create_bucket(&router, bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "the bucket {bucket:?} must be created first, got {} with body {:?}",
            created.status,
            text(&created)
        );
        if let Some(ownership) = ownership {
            let set = put_ownership_controls(&router, bucket, &[ownership]).await;
            assert_eq!(
                set.status, 200,
                "the bucket {bucket:?} must take the ownership setting {ownership:?}, got {} \
                 with body {:?}",
                set.status,
                text(&set)
            );
        }
        let written = put_object(&router, bucket, ACL_KEY, b"acl subject", &[]).await;
        assert_eq!(
            written.status, 200,
            "the bucket {bucket:?} must hold the object the rows address, got {} with body {:?}",
            written.status,
            text(&written)
        );
    }

    // The canned values a row states: one the BUCKET surface accepts, one only an OBJECT
    // accepts, one the published table names nowhere, and a published value spelled in another
    // case. On the bucket that takes no ACLs every one of them earns the same refusal.
    let values = [
        ("a value the surface accepts", "private"),
        ("a value only an object accepts", "bucket-owner-full-control"),
        ("a value the published table names nowhere", "everyone-read"),
        ("a published value in another case", "Private"),
    ];

    for (route, object_scoped) in [("PutBucketAcl", false), ("PutObjectAcl", true)] {
        let acl_uri = |bucket: &str| match object_scoped {
            false => format!("/{bucket}?acl"),
            true => format!("/{bucket}/{ACL_KEY}?acl"),
        };
        for (case, canned) in values {
            let refused = send(
                &router,
                "PUT",
                &acl_uri("acl-posture-disabled"),
                &[("x-amz-acl", canned)],
                "",
            )
            .await;
            let case = format!("{route}: {case}");
            assert_eq!(
                (
                    refused.status,
                    refused.error_code(),
                    refused.error_message()
                ),
                (
                    400,
                    ACL_NOT_SUPPORTED_CODE.to_string(),
                    ACL_NOT_SUPPORTED_MESSAGE.to_string()
                ),
                "case {case:?}: a bucket that takes no ACLs refuses the write for being that \
                 bucket, got {} with body {:?}",
                refused.status,
                text(&refused)
            );
        }

        // And on the bucket that DOES take ACLs, the value itself is judged: the accepted one is
        // carried out, and a value outside the accepted set is reported as the argument it is.
        let served = send(
            &router,
            "PUT",
            &acl_uri("acl-posture-enabled"),
            &[("x-amz-acl", "private")],
            "",
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {route:?}: a bucket whose ACLs are in force carries out an accepted value, \
             got {} with body {:?}",
            served.status,
            text(&served)
        );
        let reported = send(
            &router,
            "PUT",
            &acl_uri("acl-posture-enabled"),
            &[("x-amz-acl", "everyone-read")],
            "",
        )
        .await;
        assert_eq!(
            (reported.status, reported.error_code()),
            (400, INVALID_ARGUMENT_CODE.to_string()),
            "case {route:?}: a bucket whose ACLs are in force reports the value, got {} with \
             body {:?}",
            reported.status,
            text(&reported)
        );
        assert_eq!(
            reported.element("ArgumentName").as_deref(),
            Some("x-amz-acl"),
            "case {route:?}: that refusal names the header the value arrived on, got {:?}",
            reported.element("ArgumentName")
        );
    }
}
