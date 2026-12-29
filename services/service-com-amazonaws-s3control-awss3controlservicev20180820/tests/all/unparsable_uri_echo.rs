// SPDX-License-Identifier: CC0-1.0

//! What the `URI` element of an S3 Control refusal about the request TARGET
//! carries, driven end to end over HTTP.
//!
//! RULE: a refusal about the request target echoes the resource path that
//! target addresses UNDER THE SERVICE ROOT — this service's `/v20180820`
//! API-version segment taken off — whichever reading of the path segment refused
//! it: a segment longer than the identity it carries may be, a segment within
//! that length carrying a character the identity is not written in, and an
//! identity the resource may not be given all leave the caller the same thing to
//! change, the RESOURCE the path named. The identity in the echo is the one the
//! codec reads, the wire's own escaping resolved, and the query the request
//! carried is no part of the path.
//!
//! Recorded behaviour, not a modelled rule: the wire corpus
//! `simparity-wire-aws-v1` records S3 Control answering a `CreateAccessPoint`
//! whose name is past the modelled maximum with the resource path alone in that
//! element, as it does one within the addressable length carrying a character a
//! name may not.
//!
//! The rows below span the path spaces that answer such a refusal rather than
//! one recorded call — an access point's name and a sub-resource under it, an S3
//! on Outposts bucket address, the generic tagging surface's resource ARN, a
//! Storage Lens configuration id, an S3 Access Grants grant id, and a
//! Multi-Region Access Point name — and inside each what the rule generalises
//! over: which of the two readings refused the segment, which of the two refusal
//! classes it answered, the request method, whether the path carries a
//! sub-resource segment after the identity, whether the identity is
//! percent-escaped on the wire, and whether a query string follows the path.

use crate::access_point_lifecycle::{Emulator, Reply, ACCOUNT, XMLNS};

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::path_identifiers::MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN;
use service_com_amazonaws_s3control_awss3controlservicev20180820::state::{
    ACCESS_POINT_NAME_LEN, INVALID_ACCESS_POINT_NAME_MESSAGE, INVALID_URI_CODE,
    INVALID_URI_MESSAGE, REQUEST_INVALID_CODE, STORAGE_LENS_CONFIG_ID_LEN,
};

/// The API-version segment every route of this service is bound under, which the
/// echo of a target-level refusal carries and the echo of a resource-level one
/// does not.
const API_VERSION_PREFIX: &str = "/v20180820/";

/// The path a refusal about the request target echoes, for the request path
/// `path`: the resource path that target addresses under the service root.
///
/// `pub(crate)` because the sibling suites that drive one path space each assert
/// the same rule rather than each spelling the form out.
pub(crate) fn echoed(path: &str) -> String {
    path.strip_prefix(API_VERSION_PREFIX)
        .unwrap_or(path)
        .to_string()
}

/// One row: the case, the request it sends, and the refusal it must answer.
struct Row {
    case: &'static str,
    method: &'static str,
    /// The request path, without the query.
    path: String,
    /// The query the request carries after that path, if any — it is not part of
    /// the echo.
    query: &'static str,
    code: &'static str,
    message: &'static str,
    /// The identity as the codec reads it, for a row whose wire label carried
    /// escapes; `None` where the label needs no resolving.
    decoded_path: Option<String>,
}

impl Row {
    fn new(
        case: &'static str,
        method: &'static str,
        path: String,
        code: &'static str,
        message: &'static str,
    ) -> Self {
        Self {
            case,
            method,
            path,
            query: "",
            code,
            message,
            decoded_path: None,
        }
    }

    fn with_query(self, query: &'static str) -> Self {
        Self { query, ..self }
    }

    /// The same path with the wire's escaping resolved, which is the path the
    /// echo is built from.
    fn decoding_to(self, decoded_path: impl Into<String>) -> Self {
        Self {
            decoded_path: Some(decoded_path.into()),
            ..self
        }
    }

    /// The request URI, path and query together.
    fn uri(&self) -> String {
        match self.query.is_empty() {
            true => self.path.clone(),
            false => format!("{}?{}", self.path, self.query),
        }
    }

    /// What the `URI` element must carry.
    fn expected_echo(&self) -> String {
        echoed(self.decoded_path.as_ref().unwrap_or(&self.path))
    }
}

/// The create document the `PUT` rows carry, so a refused create is refused over
/// its target rather than over an absent member.
fn create_body() -> String {
    format!(
        "<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>reports</Bucket>\
         </CreateAccessPointRequest>"
    )
}

/// Every path space that answers a refusal about the request target, with both
/// readings wherever the space has both.
fn rows() -> Vec<Row> {
    let unaddressable_name = "a".repeat(ACCESS_POINT_NAME_LEN.end() + 1);
    let overlong_mrap = "m".repeat(MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN + 1);
    let overlong_config_id = "c".repeat(STORAGE_LENS_CONFIG_ID_LEN.end() + 1);
    vec![
        Row::new(
            "an access point name one past the addressable length, on the create",
            "PUT",
            format!("/v20180820/accesspoint/{unaddressable_name}"),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
        Row::new(
            "the same name on a sub-resource of the access point",
            "GET",
            format!("/v20180820/accesspoint/{unaddressable_name}/policy"),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
        Row::new(
            "an access point name within the length carrying a character a host has not",
            "PUT",
            "/v20180820/accesspoint/Reports-AP".to_string(),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
        Row::new(
            "a name an access point may not be given, on the create",
            "PUT",
            "/v20180820/accesspoint/reports.ap".to_string(),
            REQUEST_INVALID_CODE,
            INVALID_ACCESS_POINT_NAME_MESSAGE,
        ),
        Row::new(
            "a name an access point may not be given, on a sub-resource read",
            "GET",
            "/v20180820/accesspoint/reports-s3alias/policyStatus".to_string(),
            REQUEST_INVALID_CODE,
            INVALID_ACCESS_POINT_NAME_MESSAGE,
        ),
        Row::new(
            "a bucket addressed in neither documented form",
            "GET",
            "/v20180820/bucket/reports/policy".to_string(),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
        Row::new(
            "a tagging ARN in no form that surface addresses a resource in",
            "GET",
            "/v20180820/tags/not-an-arn".to_string(),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
        Row::new(
            "the same ARN on the untag route, which carries a query",
            "DELETE",
            "/v20180820/tags/not-an-arn".to_string(),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        )
        .with_query("tagKeys=Team"),
        Row::new(
            "a Storage Lens configuration id carrying a character an id has not",
            "GET",
            "/v20180820/storagelens/not.a.config.id".to_string(),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
        Row::new(
            "a Storage Lens configuration id one past the published maximum",
            "GET",
            format!("/v20180820/storagelens/{overlong_config_id}"),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
        Row::new(
            "an Access Grants grant id in no assigned form, with its separator escaped",
            "GET",
            "/v20180820/accessgrantsinstance/grant/abc%2D123".to_string(),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        )
        .decoding_to("/v20180820/accessgrantsinstance/grant/abc-123"),
        Row::new(
            "a Multi-Region Access Point name past the addressable length",
            "GET",
            format!("/v20180820/mrap/instances/{overlong_mrap}"),
            INVALID_URI_CODE,
            INVALID_URI_MESSAGE,
        ),
    ]
}

/// The whole rule, over every path space that answers such a refusal.
#[tokio::test]
async fn a_refusal_about_the_request_target_echoes_the_resource_path_it_addresses() {
    let emulator = Emulator::start();
    // The bucket an access point would be created over exists, so a refused
    // create below is refused over its target and not over the bucket.
    emulator.provision_bucket("the bucket every create row names", "reports");

    for row in rows() {
        let body = match row.method {
            "PUT" => create_body(),
            _ => String::new(),
        };
        let reply: Reply = emulator.call(row.method, &row.uri(), ACCOUNT, &body).await;
        let case = row.case;
        assert_eq!(
            (reply.status, reply.code().as_str(), reply.text("Message")),
            (400, row.code, Some(row.message.to_string())),
            "case {case:?}: expected 400 {} {:?}, got {} with body {}",
            row.code,
            row.message,
            reply.status,
            reply.body
        );
        let expected = row.expected_echo();
        let echoed = reply.text("URI");
        assert_eq!(
            echoed.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the refusal to echo {expected:?}, got {echoed:?} in body {}",
            reply.body
        );
        // The echo carries the resource path under the service root: never the
        // API-version segment the client sent, and never the query the request
        // carried, which is no part of the path.
        let echoed = echoed.unwrap_or_default();
        assert!(
            !echoed.starts_with(API_VERSION_PREFIX),
            "case {case:?}: expected the echo to name the resource under the service root, got \
             {echoed:?}"
        );
        assert!(
            !echoed.contains('?'),
            "case {case:?}: expected the echo to carry the path alone, got {echoed:?}"
        );
    }
}
