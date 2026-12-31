// SPDX-License-Identifier: CC0-1.0

//! The CACHE TIME a cors rule states, over the whole lexical space the published schema gives
//! that element.
//!
//! The rule under test: **an element of a bucket subresource document whose published schema
//! BOUNDS the figure it states at neither end carries a figure over the whole lexical space of
//! an XML integer — "a finite-length sequence of decimal digits with an optional leading sign",
//! which is unbounded — so a document stating one PAST the width of the 32-bit member it binds
//! is a document the API accepts, applied at the figure that member holds, and not one refused
//! as having failed to validate against the schema it satisfies. Text in no spelling of an
//! integer at all is still such a refusal.**
//!
//! Where the rule comes from:
//!
//! * `CORSRule$MaxAgeSeconds` is "the time in seconds that your browser is to cache the
//!   preflight response for the specified resource", an `integer` the model bounds at neither
//!   end — no `@range` anywhere in its shape
//!   (`smithy_query(query="shape",shape="CORSRule",
//!   model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`),
//!   so nothing the API publishes rules a figure out;
//! * the lexical space of that element is the one W3C XML Schema Part 2 §3.3.13 gives
//!   `xsd:integer`, which is unbounded — the same source
//!   `service_com_amazonaws_s3_amazons3::state::document_states_an_integer` reads a document's
//!   integer by.
//!
//! The rows differ along what the rule generalises over: the SIGN of the figure, how far past
//! the member's width it sits (the published width itself, one past it, and far past it,
//! including a figure of more digits than any Rust integer holds), the spelling of its sign, and
//! — on the other side of the rule — text that states no integer at all. The recorded call that
//! filed the issue is one row.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour: the status `PutBucketCors` answers and the cache time `GetBucketCors` reports.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_cors::{get_cors, put_cors};
use super::bucket_lifecycle::{create_bucket, router, Answer};

/// The code S3 answers a document that did not validate against the published schema with, and
/// the status it is rendered with. Spelled here rather than imported, so a wording regression
/// fails this suite.
const MALFORMED_XML: &str = "MalformedXML";
const MALFORMED_XML_STATUS: u16 = 400;
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// A `CORSRule` allowing `GET` from one origin whose `MaxAgeSeconds` states `stated` exactly as
/// written — so a row breaks nothing else about the document.
fn rule_stating(stated: &str) -> String {
    format!(
        "<CORSRule><AllowedMethod>GET</AllowedMethod>\
         <AllowedOrigin>https://app.example.com</AllowedOrigin>\
         <MaxAgeSeconds>{stated}</MaxAgeSeconds></CORSRule>"
    )
}

/// The body of `answer`, for an assertion that failed.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// Create `bucket` on `router`.
async fn bucket_on(router: &MultiServiceRouter, bucket: &str) {
    let created = create_bucket(router, bucket, None, None).await;
    assert_eq!(
        created.status,
        200,
        "case {bucket:?}: the bucket must be created first, got {} with body {:?}",
        created.status,
        body_of(&created)
    );
}

/// Every cache time the API accepts, with the figure the member holds for it: the width's own
/// bounds, which are kept exactly as stated, and the figures past either bound, which the
/// member carries at that bound.
fn accepted_rows() -> Vec<(String, String, String)> {
    let mut rows: Vec<(String, String, String)> = Vec::new();
    // Inside the member's width, both signs and the two bounds themselves: stated and reported
    // are the same figure, so a fold that touched a figure it should not shows up here.
    for stated in [
        "0",
        "3000",
        "-1",
        &i32::MAX.to_string(),
        &i32::MIN.to_string(),
    ] {
        rows.push((
            format!("a cache time of {stated}, which the member's own width holds"),
            stated.to_string(),
            stated.to_string(),
        ));
    }
    // Past the member's width: one past each bound, far past each bound, a figure of more
    // digits than any Rust integer holds, and one whose sign is spelled — each accepted and
    // applied at the figure the member carries.
    let far_above = format!("1{}", "0".repeat(39));
    let far_below = format!("-9{}", "9".repeat(39));
    for stated in [
        "2147483648",
        "+2147483648",
        "99999999999",
        far_above.as_str(),
    ] {
        rows.push((
            format!("a cache time of {stated}, past the member's width"),
            stated.to_string(),
            i32::MAX.to_string(),
        ));
    }
    for stated in ["-2147483649", "-99999999999", far_below.as_str()] {
        rows.push((
            format!("a cache time of {stated}, past the member's width"),
            stated.to_string(),
            i32::MIN.to_string(),
        ));
    }
    rows
}

#[tokio::test]
async fn a_cache_time_past_the_member_s_width_is_accepted_and_reported_at_the_width() {
    let router = router();

    for (index, (case, stated, reported)) in accepted_rows().into_iter().enumerate() {
        let bucket = format!("cors-cache-time-{index}");
        bucket_on(&router, &bucket).await;

        let put = put_cors(&router, &bucket, &rule_stating(&stated)).await;
        assert_eq!(
            put.status,
            200,
            "case {case:?}: expected the modelled 200 from PutBucketCors, got {} with body {:?}",
            put.status,
            body_of(&put)
        );

        let read = get_cors(&router, &bucket).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected HTTP 200 from GetBucketCors, got {} with body {:?}",
            read.status,
            body_of(&read)
        );
        assert_eq!(
            read.element("MaxAgeSeconds").as_deref(),
            Some(reported.as_str()),
            "case {case:?}: expected the stored rule to report the cache time {reported:?}, got \
             body {:?}",
            body_of(&read)
        );
        // The rest of the rule is untouched by the reading of its cache time.
        assert_eq!(
            read.element("AllowedMethod").as_deref(),
            Some("GET"),
            "case {case:?}: the rule's method must survive, got body {:?}",
            body_of(&read)
        );
        assert_eq!(
            read.element("AllowedOrigin").as_deref(),
            Some("https://app.example.com"),
            "case {case:?}: the rule's origin must survive, got body {:?}",
            body_of(&read)
        );
    }
}

#[tokio::test]
async fn a_cache_time_that_states_no_integer_is_refused_as_a_document_that_did_not_validate() {
    let router = router();

    // Text in no spelling of an XML integer: a word, digits with something past them, a figure
    // written with a fraction, and digits with something before them. None of these states a
    // figure at all, so the document really does not validate against the published schema.
    for (index, stated) in ["forever", "2147483648s", "3.5", "x2147483648", "- 1"]
        .into_iter()
        .enumerate()
    {
        let case = format!("a cache time stated as {stated:?}");
        let bucket = format!("cors-cache-time-unreadable-{index}");
        bucket_on(&router, &bucket).await;

        let put = put_cors(&router, &bucket, &rule_stating(stated)).await;
        assert_eq!(
            put.status,
            MALFORMED_XML_STATUS,
            "case {case:?}: expected HTTP {MALFORMED_XML_STATUS}, got {} with body {:?}",
            put.status,
            body_of(&put)
        );
        assert_eq!(
            put.error_code(),
            MALFORMED_XML,
            "case {case:?}: expected the code {MALFORMED_XML}, got {:?} with body {:?}",
            put.error_code(),
            body_of(&put)
        );
        assert_eq!(
            put.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case:?}: expected that code's own sentence, got {:?}",
            put.error_message()
        );

        // And nothing was stored: the bucket still carries no cors configuration at all.
        let read = get_cors(&router, &bucket).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: a refused document must leave the bucket without a configuration, \
             got {} with body {:?}",
            read.status,
            body_of(&read)
        );
    }
}
