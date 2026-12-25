// SPDX-License-Identifier: CC0-1.0

//! WHICH error class a refusal of the DataZone resource-TAGGING plane names in the
//! `x-amzn-errortype` response header, and in which form.
//!
//! RULE: the three operations this model binds on `/tags/{resourceArn}` are answered by the
//! shared resource-tagging layer in front of the service, so a refusal that layer decides for
//! itself carries ITS OWN error class — [`NOT_FOUND_CLASS`] at 404 for an ARN it read and
//! resolved to no resource, [`BAD_REQUEST_CLASS`] at 400 for a request it refuses outright (a
//! `resourceArn` it cannot read as an ARN, a tag key carrying the prefix AWS reserves) — and
//! never a shape this model declares, because nothing in such a request says which resource
//! class was meant. The class travels as its BARE name: no namespace in front of it and no
//! locator of a declaring namespace behind it.
//!
//! A read addressed by a TYPED identifier of one resource class keeps this model's own
//! `ResourceNotFoundException`, which does say what it looked for — the last test is that
//! contrast, so the two planes cannot drift into one.
//!
//! The rows differ along what the rule generalises over: which of the three operations
//! answered, which condition it was refused for, and the form of the identifier the call
//! addressed. What those refusals SAY — the fixed sentences — is the neighbouring suite's
//! subject ([`crate::tagging_plane_answers`]); only the first table here re-reads one, to show
//! the sentence travels under the layer's class rather than under a modelled one.

use serde_json::json;

use crate::harness::Emulator;
use crate::resource_tagging::{tags_body, tags_uri, untag_uri};

/// The tagging layer's two classes, as `service_common::tagging_refusal` states them for
/// every service that layer fronts. Written out here rather than read from the
/// implementation, so a row cannot be satisfied by reading the service's own value back.
const NOT_FOUND_CLASS: &str = "NotFoundException";
const BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The class this model declares for a read addressed by a typed identifier, which the
/// contrast below pins (`smithy_query(query="shape", shape="ResourceNotFoundException")`).
const MODELLED_NOT_FOUND_CLASS: &str = "ResourceNotFoundException";

/// The header a `restJson1` client resolves a failure's error class from.
const ERROR_TYPE: &str = "x-amzn-errortype";

/// One refusal of the plane: the case, the request, and the status and class it carries.
struct Row {
    case: String,
    method: &'static str,
    uri: String,
    body: Option<serde_json::Value>,
    status: u16,
    class: &'static str,
}

/// The three operations of the plane addressed at `arn`, each with the payload its own model
/// requires (`tags` is `@required` on `TagResource`, `tagKeys` is `@required @httpQuery` on
/// `UntagResource`, the read carries none).
fn plane_calls(arn: &str) -> Vec<(&'static str, &'static str, String, Option<serde_json::Value>)> {
    vec![
        (
            "TagResource",
            "POST",
            tags_uri(arn),
            Some(json!({ "tags": { "team": "data" } })),
        ),
        (
            "UntagResource",
            "DELETE",
            untag_uri(arn, &["team"]),
            None,
        ),
        ("ListTagsForResource", "GET", tags_uri(arn), None),
    ]
}

#[tokio::test]
async fn an_unresolved_arn_is_refused_under_the_tagging_layers_not_found_class() {
    let dz = Emulator::new();
    let stored = dz.available_domain_arn("tagging-class-not-found").await;

    // The rows differ along HOW the ARN fails to resolve: unknown, elsewhere, another
    // account, another resource class, another partition — each still an ARN the layer can
    // read, so each earns the not-found class rather than the bad-request one.
    let unresolved: Vec<(&str, String)> = vec![
        (
            "a well-formed ARN naming no stored resource",
            "arn:aws:datazone:us-west-2:000000000000:domain/dzd_absent".to_string(),
        ),
        (
            "a stored resource's ARN in another region",
            stored.replace("us-west-2", "eu-west-1"),
        ),
        (
            "a stored resource's ARN in another account",
            stored.replace("000000000000", "123456789012"),
        ),
        (
            "an ARN naming another resource kind",
            "arn:aws:datazone:us-west-2:000000000000:project/prj_absent".to_string(),
        ),
        (
            "an ARN in another partition",
            "arn:aws-cn:datazone:cn-north-1:000000000000:domain/dzd_absent".to_string(),
        ),
    ];

    for (case, arn) in unresolved {
        for (operation, method, uri, body) in plane_calls(&arn) {
            let answer = dz.call(method, &uri, body).await;
            assert_eq!(
                (answer.status, answer.h(ERROR_TYPE).as_str()),
                (404, NOT_FOUND_CLASS),
                "case {case:?}/{operation}: expected 404 {NOT_FOUND_CLASS}, got {} {:?} {:?}",
                answer.status,
                answer.h(ERROR_TYPE),
                answer.body
            );
            // The sentence travels under that class, and names nothing of the request.
            let message = answer.s("message");
            assert!(
                !message.contains(&arn),
                "case {case:?}/{operation}: the ARN must not be echoed, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_request_the_layer_refuses_outright_carries_its_bad_request_class() {
    let dz = Emulator::new();
    let stored = dz.available_domain_arn("tagging-class-bad-request").await;
    let reserved = |key: &str| tags_body(&[(key.to_string(), "someone".to_string())]);

    let mut rows: Vec<Row> = Vec::new();
    // Text the layer cannot read as an ARN at all, on each of the three operations: the rows
    // differ along the form the identifier takes.
    for (case, candidate) in [
        ("text that is not an ARN at all", "not-an-arn".to_string()),
        ("an ARN of another service", "arn:aws:s3:::example-bucket".to_string()),
        (
            "a DataZone ARN with an empty resource part",
            "arn:aws:datazone:us-west-2:000000000000:".to_string(),
        ),
        (
            "an ARN missing its partition",
            "arn::datazone:us-west-2:000000000000:domain/dzd_x".to_string(),
        ),
    ] {
        for (operation, method, uri, body) in plane_calls(&candidate) {
            rows.push(Row {
                case: format!("{case} ({operation})"),
                method,
                uri,
                body,
                status: 400,
                class: BAD_REQUEST_CLASS,
            });
        }
    }
    // A tag key carrying the prefix AWS reserves, in each letter case and beside an
    // admissible key: decided from the keys the request carries, on a resource that exists.
    for (case, key) in [
        ("a reserved key in lower case", "aws:createdBy"),
        ("a reserved key in upper case", "AWS:cloudformation"),
        ("a reserved key in mixed case", "Aws:Region"),
        ("the reserved prefix alone", "aws:"),
    ] {
        rows.push(Row {
            case: case.to_string(),
            method: "POST",
            uri: tags_uri(&stored),
            body: Some(reserved(key)),
            status: 400,
            class: BAD_REQUEST_CLASS,
        });
    }

    for Row {
        case,
        method,
        uri,
        body,
        status,
        class,
    } in rows
    {
        let answer = dz.call(method, &uri, body).await;
        assert_eq!(
            (answer.status, answer.h(ERROR_TYPE).as_str()),
            (status, class),
            "case {case:?}: expected {status} {class}, got {} {:?} {:?}",
            answer.status,
            answer.h(ERROR_TYPE),
            answer.body
        );
    }
}

#[tokio::test]
async fn the_class_is_named_bare_and_a_success_names_none() {
    let dz = Emulator::new();
    let arn = dz.available_domain_arn("tagging-class-form").await;

    // The FORM: the whole header value is the class token — nothing before it and nothing
    // after it — so a client comparing the header to the class name resolves the error.
    let refused = dz
        .call(
            "POST",
            &tags_uri("arn:aws:datazone:us-west-2:000000000000:domain/dzd_absent"),
            Some(json!({ "tags": { "team": "data" } })),
        )
        .await;
    let named = refused.h(ERROR_TYPE);
    assert_eq!(
        named, NOT_FOUND_CLASS,
        "expected the bare class token, got {named:?}"
    );
    assert!(
        !named.contains(':') && !named.contains('#'),
        "expected no namespace and no locator in the header, got {named:?}"
    );

    // A success names no class at all, whichever of the three answered it.
    let tagged = dz
        .call(
            "POST",
            &tags_uri(&arn),
            Some(tags_body(&[("team".to_string(), "data".to_string())])),
        )
        .await;
    assert_eq!(
        tagged.status, 204,
        "the fixture tag write must succeed, got {} {:?}",
        tagged.status, tagged.body
    );
    for (case, method, uri, body) in plane_calls(&arn) {
        let answer = dz.call(method, &uri, body).await;
        assert!(
            answer.status < 300,
            "case {case:?}: expected a success, got {} {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.h(ERROR_TYPE),
            "<absent>",
            "case {case:?}: a success names no error class, got {:?}",
            answer.h(ERROR_TYPE)
        );
    }
}

#[tokio::test]
async fn a_typed_lookup_keeps_this_models_own_not_found_class() {
    let dz = Emulator::new();
    let domain = dz.available_domain("tagging-class-typed").await;

    // The contrast: a read addressed by a typed identifier of one resource class is this
    // service's own, so it answers the modelled shape — which the tagging layer's class must
    // not have replaced.
    for (case, uri) in [
        (
            "a project of a stored domain",
            format!("/v2/domains/{domain}/projects/prj_absent"),
        ),
        (
            "a domain unit of a stored domain",
            format!("/v2/domains/{domain}/domain-units/dzu_absent"),
        ),
    ] {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            (answer.status, answer.h(ERROR_TYPE).as_str()),
            (404, MODELLED_NOT_FOUND_CLASS),
            "case {case:?}: expected 404 {MODELLED_NOT_FOUND_CLASS}, got {} {:?} {:?}",
            answer.status,
            answer.h(ERROR_TYPE),
            answer.body
        );
    }
}
