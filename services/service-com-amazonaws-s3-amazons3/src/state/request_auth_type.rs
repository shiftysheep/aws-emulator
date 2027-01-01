// SPDX-License-Identifier: CC0-1.0

//! HOW the request this thread is serving presented its credential, and the condition key a
//! policy is decided against it by.
//!
//! "`s3:authType` — restrict incoming requests to a specific authentication method" (Amazon S3
//! User Guide, *Actions, resources, and condition keys for Amazon S3*), whose values name the
//! three presentations S3 accepts a credential in: in the `Authorization` header of a signed
//! request ([`REST_HEADER`]), in the query string of a presigned one ([`REST_QUERY_STRING`])
//! and in the fields of a browser form submission ([`POST`]). So a bucket policy that admits
//! only header-signed reads, or denies presigned ones, is a statement about the request's own
//! presentation and nothing else — which is what makes a presigned URL refusable at all.
//!
//! A request presenting NO credential answers the key with nothing: there is no authentication
//! method to name. The key is PUBLISHED beside the context, so that absence is decided rather
//! than unknown.
//!
//! Not state: a request-scoped note, for the same reason [`crate::state::stated_referer`]'s is
//! — the decision a policy is taken by is reached from a store that is handed the action, the
//! resource and the caller rather than the request. The discipline is that module's:
//! [`remember`] is called for EVERY request this service claims, from the routing seam the
//! framework reaches with the whole request, and [`presented`] READS the note rather than
//! taking it, because one request's authorization may be decided more than once.

use std::cell::Cell;

/// The condition key the presentation answers (see the module docs). The ONE spelling of it,
/// read by every decision of this service that is taken over a policy document.
pub(crate) const CONDITION_KEY: &str = "s3:authType";

/// The value the key carries for a request whose credential travels in its `Authorization`
/// header — the presentation every SDK call uses.
pub(crate) const REST_HEADER: &str = "REST-HEADER";

/// The value it carries for a request whose credential travels in the QUERY STRING: a
/// presigned URL, which is the whole of what such a request presents.
pub(crate) const REST_QUERY_STRING: &str = "REST-QUERY-STRING";

/// The value it carries for a BROWSER FORM submission, whose credential travels in the fields
/// of the form rather than in the head of the request
/// ([`crate::service::post_object`] serves those).
pub(crate) const POST: &str = "POST";

thread_local! {
    /// How the request this thread is serving presented its credential, for the length of that
    /// one request.
    static PRESENTED: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Record `auth_type` as the presentation the request this thread is serving used, `None` for
/// a request presenting no credential at all.
///
/// Called for EVERY request this service claims, so the note a decision reads is always its
/// own request's.
pub(crate) fn remember(auth_type: Option<&'static str>) {
    PRESENTED.with(|note| note.set(auth_type));
}

/// Which of the three presentations a request using `authorization` as its `Authorization`
/// header, `query` as its query string and arriving as a browser form submission where
/// `browser_form` says so, presented its credential in — and `None` for one presenting none.
///
/// The order is the order the presentations exclude one another: a form submission carries its
/// credential in the form whatever its head says, a credential in the `Authorization` header is
/// a header-signed request, and a request carrying one only in its query string is a presigned
/// one. Which requests present no credential at all is the crate's one reading of that question
/// ([`crate::state::presents_no_credential`]), so this note and the anonymous caller agree
/// about which requests speak for nobody.
#[must_use]
pub(crate) fn of_request(
    authorization: Option<&str>,
    query: &str,
    browser_form: bool,
) -> Option<&'static str> {
    if browser_form {
        return Some(POST);
    }
    if super::presents_no_credential(authorization, query) {
        return None;
    }
    match authorization.is_some_and(|value| !value.trim().is_empty()) {
        true => Some(REST_HEADER),
        false => Some(REST_QUERY_STRING),
    }
}

/// The presentation recorded for the request being served, READ rather than taken (see the
/// module docs).
#[must_use]
pub(crate) fn presented() -> Option<&'static str> {
    PRESENTED.with(Cell::get)
}

/// The condition context the presentation contributes: one pair for a request that presented a
/// credential, and nothing at all for one that presented none — the value's own absence,
/// decided rather than unknown because the key is PUBLISHED beside the context.
#[must_use]
pub(crate) fn conditions() -> Vec<(String, String)> {
    presented()
        .map(|auth_type| (CONDITION_KEY.to_string(), auth_type.to_string()))
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the presentation table: the case, the `Authorization` header the request
    /// carried (`None` for one sending none), its query string, whether it arrived as a
    /// browser form submission, and the value the key must then carry (`None` for a request
    /// presenting no credential at all).
    type PresentationRow = (
        &'static str,
        Option<&'static str>,
        &'static str,
        bool,
        Option<&'static str>,
    );

    /// RULE: the presentation a request used is the value the condition key carries — the
    /// header form for a credential in the `Authorization` header, the query-string form for a
    /// presigned one, the form value for a browser submission — and a request presenting no
    /// credential carries no value for the key.
    #[test]
    fn the_presentation_is_the_value_the_condition_key_carries() {
        // Rows differ along what the rule generalises over: which presentation carried the
        // credential, how it was spelled, and whether anything was presented at all.
        let rows: &[PresentationRow] = &[
            (
                "a header-signed request",
                Some("AWS4-HMAC-SHA256 Credential=AKIA/20240101/us-east-1/s3/aws4_request"),
                "",
                false,
                Some(REST_HEADER),
            ),
            (
                "a presigned request",
                None,
                "X-Amz-Credential=AKIA%2F20240101%2Fus-east-1%2Fs3%2Faws4_request&X-Amz-Signature=ab",
                false,
                Some(REST_QUERY_STRING),
            ),
            (
                "a legacy presigned request",
                None,
                "AWSAccessKeyId=AKIA&Signature=ab&Expires=1",
                false,
                Some(REST_QUERY_STRING),
            ),
            (
                "a browser form submission",
                None,
                "",
                true,
                Some(POST),
            ),
            (
                "a browser form submission beside a header",
                Some("AWS4-HMAC-SHA256 Credential=AKIA"),
                "",
                true,
                Some(POST),
            ),
            ("a request presenting nothing", None, "", false, None),
            ("a request whose header is blank", Some("   "), "", false, None),
            (
                "a request naming a credential field without filling it",
                None,
                "X-Amz-Credential=",
                false,
                None,
            ),
        ];
        for (case, authorization, query, browser_form, expected) in rows {
            let actual = of_request(*authorization, query, *browser_form);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            remember(actual);
            let answered = conditions();
            let carried = answered
                .iter()
                .find(|(key, _)| key == CONDITION_KEY)
                .map(|(_, value)| value.as_str());
            assert_eq!(
                carried, *expected,
                "case {case:?}: expected {CONDITION_KEY} to carry {expected:?}, got {carried:?}"
            );
        }
        // The note belongs to the request that recorded it: the next request's own value
        // replaces it rather than being read beside it.
        remember(None);
        assert!(
            conditions().is_empty(),
            "a request presenting no credential must answer the key with nothing, got {:?}",
            conditions()
        );
    }
}
