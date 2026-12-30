// SPDX-License-Identifier: CC0-1.0

//! The error CLASS this interface names on every answer it refuses.
//!
//! The Extension is reached over the local HTTP interface the AWS Cloud Extensions runtime
//! serves inside a sandbox rather than over a regional endpoint
//! ("By default, send requests to http://localhost:5333/appconfig",
//! `smithy_query(query="doc",shape="AppConfig")`), and a caller of that interface reads WHICH
//! class of failure it was from the header an AWS endpoint names an error shape in — the same
//! header the other extension surface a sandbox serves names a refusal's class in
//! (`service-com-amazonaws-lambda-awsgirapiservice`'s parameters-and-secrets extension). So a
//! refusal of this interface carries the class in BOTH places a client of it reads one: the
//! body's `__type`, which the protocol writes, and [`ERROR_TYPE_HEADER`], which this module
//! adds beside it.
//!
//! It is read OFF the answer rather than decided here: the class named is the one the body
//! already names, so the header cannot disagree with the document beside it, and an answer that
//! names no class at all — every success — carries no such header.

use ::aws_smithy_runtime_api::http::Response as RtResponse;

/// The header the class of a failure is named in, which is where a client of an AWS endpoint
/// reads an error class from.
pub(crate) const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The member an error document names its shape in, on the protocol this service speaks.
const SHAPE_MEMBER: &str = "__type";

/// The lowest status an answer that names a failure carries.
const FIRST_FAILURE_STATUS: u16 = 400;

/// Name the class of the failure `response` reports in [`ERROR_TYPE_HEADER`], where it reports
/// one; leave every other answer exactly as it stands.
///
/// The class is the BARE shape name, as a client of an AWS endpoint reads one: a `__type` the
/// protocol wrote namespace-qualified names the same shape after its namespace.
pub(crate) fn named_on(response: &mut RtResponse) {
    if response.status().as_u16() < FIRST_FAILURE_STATUS {
        return;
    }
    let Some(class) = response
        .body()
        .bytes()
        .and_then(|body| ::serde_json::from_slice::<::serde_json::Value>(body).ok())
        .and_then(|document| {
            let named = document.get(SHAPE_MEMBER)?.as_str()?;
            let bare = named.rsplit('#').next().unwrap_or(named);
            (!bare.is_empty()).then(|| bare.to_string())
        })
    else {
        return;
    };
    response.headers_mut().insert(ERROR_TYPE_HEADER, class);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// An answer of `status` carrying `body`.
    fn answered(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            ::aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body.to_string()),
        )
    }

    /// RULE: an answer that names a failure carries that failure's class in the header beside
    /// the body, and an answer that names none carries no such header.
    ///
    /// The rows differ along what the rule generalises over: the status, whether the body names
    /// a shape, whether that name is namespace-qualified, and the bodies that name none.
    #[test]
    fn the_class_named_in_the_body_is_named_in_the_header() {
        // (the case, the status, the body, the class the header names)
        let rows: Vec<(&str, u16, &str, Option<&str>)> = vec![
            (
                "a refused request",
                400,
                r#"{"__type":"ValidationException","message":"no"}"#,
                Some("ValidationException"),
            ),
            (
                "a namespace-qualified shape name",
                400,
                r#"{"__type":"com.amazonaws.appconfigcloudextension#ValidationException"}"#,
                Some("ValidationException"),
            ),
            (
                "a server failure",
                500,
                r#"{"__type":"InternalServerException","message":"no"}"#,
                Some("InternalServerException"),
            ),
            (
                "a served read",
                200,
                r#"{"content":"e30=","__type":"NotAnError"}"#,
                None,
            ),
            ("a failure naming no shape", 400, r#"{"message":"no"}"#, None),
            ("a failure carrying no document", 400, "", None),
            ("a failure carrying no JSON", 400, "not json", None),
        ];
        for (case, status, body, class) in rows {
            let mut response = answered(status, body);
            named_on(&mut response);
            let named = response
                .headers()
                .get(ERROR_TYPE_HEADER)
                .map(str::to_string);
            assert_eq!(
                named.as_deref(),
                class,
                "case {case:?}: expected the header to name {class:?}"
            );
        }
    }
}
