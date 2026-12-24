// SPDX-License-Identifier: CC0-1.0

//! The LEXICAL SPACE of the elements of a `WebsiteConfiguration` the published schema types as
//! a NUMBER: the two that carry an HTTP status code.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite in this crate owns), so what is pinned is the wire document a client
//! parses rather than any validator's internals.
//!
//! The rule under test: an element the published schema types as a number has to carry text
//! written in the lexical space of a number, so a document whose numeric element states
//! something that is no number at all does not validate against that schema — it is refused
//! `MalformedXML` with that code's own fixed sentence, BEFORE the member's own rule about which
//! numbers it may carry is read. Text that IS a number and names a value outside the class the
//! member publishes is the other refusal: the member's own, naming the number the document
//! stated.
//!
//! The rows span the class rather than restating one recorded document: each table is driven
//! over BOTH numeric elements of the document — the redirect code and the error code a routing
//! rule is conditioned on — and the texts differ in HOW they depart from the space (a word, a
//! fraction, another base, digits with a suffix, digits with a separator, a sign on its own,
//! digits outside ASCII) and, for the value rows, in WHERE the number falls relative to the
//! published class (each bound, one past each bound, zero, a negative, a figure past every
//! status there is, a code from the other member's class, and a number of the redirect
//! HUNDRED that is no status code at all).

use service_com_amazonaws_s3_amazons3::state::{
    HTTP_ERROR_CODES, HTTP_REDIRECT_CODES, WEBSITE_DOCUMENT_NUMERIC_ELEMENTS,
    WEBSITE_DOCUMENT_SCHEMA,
};

use super::bucket_lifecycle::{create_bucket, router};
use super::bucket_website::{
    get_website, index_document, put_website, routing_rule, routing_rules,
};

/// The element a routing rule's REDIRECT states its status code in.
const REDIRECT_CODE_ELEMENT: &str = "HttpRedirectCode";

/// The element a routing rule's CONDITION states the status code it applies on in.
const ERROR_CODE_ELEMENT: &str = "HttpErrorCodeReturnedEquals";

/// The fixed sentence S3 sends with `MalformedXML`: it states the fault class and interpolates
/// nothing of the document.
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// A website configuration whose one routing rule states `text` in the status-code element
/// `element`.
///
/// Both elements carry a status code, in the two containers of one `RoutingRule`, so one table
/// drives both by naming the element it fills.
fn configuration_stating(element: &str, text: &str) -> String {
    let (condition, redirect) = match element {
        ERROR_CODE_ELEMENT => (
            format!("<Condition><{element}>{text}</{element}></Condition>"),
            "<Redirect><HostName>moved.example.com</HostName></Redirect>".to_string(),
        ),
        _ => (
            "<Condition><KeyPrefixEquals>docs/</KeyPrefixEquals></Condition>".to_string(),
            format!(
                "<Redirect><HostName>moved.example.com</HostName>\
                 <{element}>{text}</{element}></Redirect>"
            ),
        ),
    };
    format!(
        "{}{}",
        index_document("index.html"),
        routing_rules(&[routing_rule(&condition, &redirect)])
    )
}

/// The sentence S3 refuses the status `code` stated in `element` with: the member's own, which
/// states the class that element's value has to fall in and names the number the document
/// stated.
fn value_refusal_sentence(element: &str, code: &str) -> String {
    match element {
        ERROR_CODE_ELEMENT => format!(
            "The provided HTTP error code ({code}) is not valid. Valid codes are 4XX or 5XX."
        ),
        _ => format!(
            "The provided HTTP redirect code ({code}) is not valid. Valid codes are 3XX except \
             300."
        ),
    }
}

/// Text that states something which is NO number, in each way text departs from the lexical
/// space of one.
///
/// Source: W3C XML Schema Part 2, §3.3.13 — the lexical representation of an integer is a
/// sequence of decimal digits with an optional leading sign, so each of these is outside it.
const TEXT_STATING_NO_NUMBER: &[&str] = &[
    // A word, which is how a caller spells the status it meant by name.
    "abc",
    "found",
    // The class itself rather than a code in it.
    "3XX",
    // A number written in another lexical space: a fraction, and another base.
    "30.1",
    "0x12d",
    // Digits with text attached, and two numbers with a separator between them.
    "301px",
    "301 302",
    "301,302",
    // A sign with no digits after it.
    "-",
    // Digits that are not the decimal digits (Arabic-Indic "301").
    "\u{663}\u{660}\u{661}",
];

#[tokio::test]
async fn a_status_code_element_stating_no_number_does_not_validate() {
    let router = router();
    let bucket = "website-status-code-lexical-space";
    create_bucket(&router, bucket, None, None).await;

    // The configuration the bucket holds throughout: a document refused for the schema it
    // departs from must leave it exactly as it is.
    let held = format!(
        "{}{}",
        index_document("home.html"),
        routing_rules(&[routing_rule(
            "<Condition><KeyPrefixEquals>held/</KeyPrefixEquals></Condition>",
            "<Redirect><HostName>held.example.com</HostName>\
             <HttpRedirectCode>302</HttpRedirectCode></Redirect>",
        )])
    );
    let stored = put_website(&router, bucket, &held).await;
    assert_eq!(
        stored.status,
        200,
        "the held configuration must be accepted, got {} with body {:?}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );

    for element in [REDIRECT_CODE_ELEMENT, ERROR_CODE_ELEMENT] {
        for text in TEXT_STATING_NO_NUMBER {
            let case = format!("{element} stating {text:?}");
            let refused = put_website(&router, bucket, &configuration_stating(element, text)).await;
            assert_eq!(
                refused.status,
                400,
                "case {case:?}: expected HTTP 400, got {} with body {:?}",
                refused.status,
                String::from_utf8_lossy(&refused.body)
            );
            assert_eq!(
                refused.error_code(),
                "MalformedXML",
                "case {case:?}: expected error code \"MalformedXML\", got {:?} with body {:?}",
                refused.error_code(),
                String::from_utf8_lossy(&refused.body)
            );
            assert_eq!(
                refused.error_message(),
                MALFORMED_XML_MESSAGE,
                "case {case:?}: expected the fixed schema sentence, got {:?}",
                refused.error_message()
            );
            let read = get_website(&router, bucket).await;
            assert_eq!(
                read.element("HostName"),
                Some("held.example.com".to_string()),
                "case {case:?}: a refused put must leave the stored configuration untouched, \
                 got body {:?}",
                String::from_utf8_lossy(&read.body)
            );
        }
    }
}

#[tokio::test]
async fn a_status_code_outside_its_class_is_refused_for_the_number_it_stated() {
    let router = router();
    let bucket = "website-status-code-value-class";
    create_bucket(&router, bucket, None, None).await;

    // (the element, the text the document states, the code its refusal names). A number the
    // member may not carry is the MEMBER's refusal, which names the number the document stated
    // — one past each published bound, a zero, a negative, a figure past every status there is,
    // and a code from the other member's class.
    let mut rows: Vec<(&str, String, String)> = Vec::new();
    for (element, outside) in [
        (
            REDIRECT_CODE_ELEMENT,
            vec![
                (HTTP_REDIRECT_CODES.start() - 1).to_string(),
                (HTTP_REDIRECT_CODES.end() + 1).to_string(),
                "0".to_string(),
                "-301".to_string(),
                "99999999999".to_string(),
                "404".to_string(),
                // A number of the 3xx HUNDRED that is no status code at all: the class a
                // redirect code falls in is the statuses the specification DEFINES, not every
                // number between 300 and 399, so a rule stated with one could never be applied.
                "350".to_string(),
            ],
        ),
        (
            ERROR_CODE_ELEMENT,
            vec![
                (HTTP_ERROR_CODES.start() - 1).to_string(),
                (HTTP_ERROR_CODES.end() + 1).to_string(),
                "0".to_string(),
                "-404".to_string(),
                "99999999999".to_string(),
                "301".to_string(),
            ],
        ),
    ] {
        for code in outside {
            rows.push((element, code.clone(), code));
        }
    }
    // An element stating only the whitespace that surrounds markup states no value at all,
    // which is the member's own absence rather than text outside the space: S3 reads it as the
    // zero a status defaults to and names that zero.
    rows.push((REDIRECT_CODE_ELEMENT, "   ".to_string(), "0".to_string()));

    for (element, text, named) in rows {
        let case = format!("{element} stating {text:?}");
        let refused = put_website(&router, bucket, &configuration_stating(element, &text)).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert_eq!(
            refused.error_code(),
            "InvalidRequest",
            "case {case:?}: expected error code \"InvalidRequest\", got {:?} with body {:?}",
            refused.error_code(),
            String::from_utf8_lossy(&refused.body)
        );
        assert_eq!(
            refused.error_message(),
            value_refusal_sentence(element, &named),
            "case {case:?}: expected the member's own sentence naming {named:?}, got {:?}",
            refused.error_message()
        );
    }
}

#[tokio::test]
async fn a_status_code_inside_its_class_is_stored_and_reported_back() {
    let router = router();
    let bucket = "website-status-code-in-class";
    create_bucket(&router, bucket, None, None).await;

    // Each published bound of the two classes, and one value inside each: a number the member
    // may carry is stored and reported back exactly as the document spelled it.
    let mut rows: Vec<(&str, String)> = Vec::new();
    for code in [
        HTTP_REDIRECT_CODES.start().to_string(),
        "307".to_string(),
        HTTP_REDIRECT_CODES.end().to_string(),
    ] {
        rows.push((REDIRECT_CODE_ELEMENT, code));
    }
    for code in [
        HTTP_ERROR_CODES.start().to_string(),
        "404".to_string(),
        HTTP_ERROR_CODES.end().to_string(),
    ] {
        rows.push((ERROR_CODE_ELEMENT, code));
    }

    for (element, code) in rows {
        let case = format!("{element} stating {code:?}");
        let stored = put_website(&router, bucket, &configuration_stating(element, &code)).await;
        assert_eq!(
            stored.status,
            200,
            "case {case:?}: expected the configuration to be stored, got {} with body {:?}",
            stored.status,
            String::from_utf8_lossy(&stored.body)
        );

        let read = get_website(&router, bucket).await;
        assert_eq!(
            read.element(element),
            Some(code.clone()),
            "case {case:?}: the reported configuration must carry the stated code, got body {:?}",
            String::from_utf8_lossy(&read.body)
        );
    }
}

#[test]
fn every_numeric_element_is_a_leaf_the_published_schema_declares() {
    for element in WEBSITE_DOCUMENT_NUMERIC_ELEMENTS {
        let declared = WEBSITE_DOCUMENT_SCHEMA
            .iter()
            .any(|(_, children)| children.contains(element));
        assert!(
            declared,
            "case {element:?}: a numeric element must be one the published schema declares \
             inside a container of this document"
        );
        // A LEAF carries text, not elements, so it has no row of its own naming children: an
        // element typed as a number is one whose TEXT states the number.
        let children = WEBSITE_DOCUMENT_SCHEMA
            .iter()
            .find(|(name, _)| name == element)
            .map(|(_, children)| *children);
        assert_eq!(
            children, None,
            "case {element:?}: a numeric element carries text, not elements, so the schema must \
             declare no children for it, got {children:?}"
        );
    }
}
