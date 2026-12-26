// SPDX-License-Identifier: CC0-1.0

//! What a bucket policy conditioned on the NETWORK PATH a request travelled decides, driven
//! over the wire this service speaks.
//!
//! The rule under test: a request S3 serves answers the VPC-path condition keys —
//! "`aws:SourceVpc` — the VPC the request came through" and "`aws:VpcSourceIp` — the IP address
//! from which a request is made, present only when the request is made through a VPC endpoint"
//! (AWS General Reference, *Global condition context keys*) — and this service ANSWERS them, so
//! a clause over either is DECIDED rather than left open: a request made by code an emulated
//! service placed inside a VPC carries that VPC and the private address its interface holds
//! (`service_common::vpc_attributed_calls`, written by the placing service under the credential
//! the run's calls are signed with), and every other request carries neither.
//!
//! That is what makes the guardrail AWS publishes for a bucket confined to one VPC — a `Deny` of
//! every write whose `aws:SourceVpc` is not that VPC — enforceable: the write from outside is
//! refused because the negated comparison is satisfied by the key's ABSENCE, while the compute
//! inside the VPC is served.
//!
//! The rows span what the rule generalises over: whether the request carries a VPC attribution
//! at all, whether the VPC it carries is the one the policy names, which operator the clause is
//! written with (a negated comparison, a `Null` asking for absence, a plain comparison), and
//! which of the two keys it is written over.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{put_bucket_policy, router_with_engine, send_bytes_signed, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The Region every request below is signed for, and the endpoint host it is addressed to.
const REGION: &str = "us-east-1";

/// See [`REGION`]: the Regional endpoint, which carries no bucket, so every request is
/// path-style.
const ENDPOINT_HOST: &str = "s3.us-east-1.amazonaws.com";

/// The access key id every request below presents. Nothing else about the caller changes
/// between the rows: what differs is whether the shared directory records that credential's
/// calls as made from inside a VPC.
const KEY_ID: &str = "AKIDEXAMPLE";

/// The VPC the policies below confine the bucket to.
const CONFINED_VPC: &str = "vpc-0123456789abcdef0";

/// Another VPC, which a run placed in it is not confined to.
const OTHER_VPC: &str = "vpc-0fedcba9876543210";

/// The private address an attributed run's interface holds, which `aws:VpcSourceIp` carries.
const SOURCE_ADDRESS: &str = "10.42.1.17";

/// The interface VPC endpoint a policy of the two-key shape names, which this emulator never
/// says a call traversed (`aws:SourceVpce` — see the published-key list).
const ENDPOINT_ID: &str = "vpce-0123456789abcdef0";

/// The bytes every write below carries. A policy is about who may write, not about what is
/// written, so one payload serves every row.
const BODY: &[u8] = b"vpc-confined-payload";

/// The key every write below addresses.
const KEY: &str = "out/report.json";

/// The code and message S3 refuses an unauthorized request with (Amazon S3 "Error responses":
/// `AccessDenied`, HTTP 403).
const ACCESS_DENIED: &str = "AccessDenied";

/// The `Authorization` header a request signed with [`KEY_ID`] carries; this harness verifies
/// no signature (see [`super::bucket_lifecycle`]).
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={KEY_ID}/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One `PutObject` of [`BODY`] at [`KEY`], signed with [`KEY_ID`].
async fn write_object(router: &MultiServiceRouter, bucket_name: &str) -> Answer {
    send_bytes_signed(
        router,
        &authorization(),
        "PUT",
        ENDPOINT_HOST,
        &format!("/{bucket_name}/{KEY}"),
        &[],
        BODY,
    )
    .await
}

/// Record that every call signed with [`KEY_ID`] is made from inside `vpc_id`, carrying
/// `address` — exactly what the service that PLACED a run in that VPC records, under the
/// credential the run's calls are signed with.
fn placed_in_vpc(engine: &Arc<engine::InMemoryEngine>, vpc_id: &str, address: Option<&str>) {
    let now = SystemTime::now();
    engine
        .state::<service_common::vpc_attributed_calls::VpcAttributedCalls>()
        .lock()
        .remember(
            KEY_ID,
            service_common::vpc_attributed_calls::VpcAttributedCall {
                vpc_id: vpc_id.to_string(),
                source_address: address.map(str::to_string),
                expires_at: now + Duration::from_secs(600),
            },
            now,
        );
}

/// A bucket policy carrying ONE `Deny` of every write whose `clause` holds, which is the shape
/// of the guardrail a bucket confined to one VPC carries.
fn denied_unless(bucket_name: &str, clause: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
         \"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
         \"Resource\":\"arn:aws:s3:::{bucket_name}/*\",\"Condition\":{clause}}}]}}"
    )
}

/// One row: the clause the bucket's policy denies writes under, where the request was placed,
/// and the HTTP status the write must answer.
struct Row {
    case: &'static str,
    /// The `Condition` the `Deny` carries.
    clause: String,
    /// The VPC the caller's run was placed in, or `None` for a request no run made.
    placed_in: Option<&'static str>,
    /// The private address that placement recorded, when it recorded one.
    address: Option<&'static str>,
    /// The status the write must answer: 200 for a write the policy does not deny, 403 for one
    /// it does.
    status: u16,
}

/// The rows.
fn rows(bucket_name: &str) -> Vec<Row> {
    let not_the_vpc = format!("{{\"StringNotEquals\":{{\"aws:SourceVpc\":\"{CONFINED_VPC}\"}}}}");
    let no_vpc_at_all = "{\"Null\":{\"aws:SourceVpc\":\"true\"}}".to_string();
    let is_the_vpc = format!("{{\"StringEquals\":{{\"aws:SourceVpc\":\"{CONFINED_VPC}\"}}}}");
    let not_the_address =
        format!("{{\"StringNotEquals\":{{\"aws:VpcSourceIp\":\"{SOURCE_ADDRESS}\"}}}}");
    let both_keys = format!(
        "{{\"StringNotEquals\":{{\"aws:SourceVpc\":\"{CONFINED_VPC}\",\
         \"aws:SourceVpce\":\"{ENDPOINT_ID}\"}}}}"
    );
    let not_the_endpoint =
        format!("{{\"StringNotEquals\":{{\"aws:SourceVpce\":\"{ENDPOINT_ID}\"}}}}");
    let _ = bucket_name;
    vec![
        Row {
            case: "a write from outside any VPC, denied unless it comes through the VPC",
            clause: not_the_vpc.clone(),
            placed_in: None,
            address: None,
            status: 403,
        },
        Row {
            case: "a write from inside that VPC, denied unless it comes through it",
            clause: not_the_vpc.clone(),
            placed_in: Some(CONFINED_VPC),
            address: Some(SOURCE_ADDRESS),
            status: 200,
        },
        Row {
            case: "a write from inside ANOTHER VPC, denied unless it comes through it",
            clause: not_the_vpc,
            placed_in: Some(OTHER_VPC),
            address: Some(SOURCE_ADDRESS),
            status: 403,
        },
        Row {
            case: "a write from outside any VPC, denied where the key is absent",
            clause: no_vpc_at_all.clone(),
            placed_in: None,
            address: None,
            status: 403,
        },
        Row {
            case: "a write from inside the VPC, denied where the key is absent",
            clause: no_vpc_at_all,
            placed_in: Some(CONFINED_VPC),
            address: Some(SOURCE_ADDRESS),
            status: 200,
        },
        Row {
            case: "a write from inside the VPC, denied where it IS that VPC",
            clause: is_the_vpc.clone(),
            placed_in: Some(CONFINED_VPC),
            address: Some(SOURCE_ADDRESS),
            status: 403,
        },
        Row {
            case: "a write from outside any VPC, denied where it IS that VPC",
            clause: is_the_vpc,
            placed_in: None,
            address: None,
            status: 200,
        },
        Row {
            case: "a write from the interface that address belongs to",
            clause: not_the_address.clone(),
            placed_in: Some(CONFINED_VPC),
            address: Some(SOURCE_ADDRESS),
            status: 200,
        },
        Row {
            case: "a write from a placement that recorded no address",
            clause: not_the_address,
            placed_in: Some(CONFINED_VPC),
            address: None,
            status: 403,
        },
        // The guardrail AWS publishes for a bucket reached through a VPC ENDPOINT names the
        // endpoint key beside the VPC one, and every key of one operator block has to match for
        // the clause to hold: a write from inside the VPC therefore does not satisfy it, and one
        // from outside satisfies both halves.
        Row {
            case: "a write from outside any VPC, denied unless it comes through the VPC or its \
                   endpoint",
            clause: both_keys.clone(),
            placed_in: None,
            address: None,
            status: 403,
        },
        Row {
            case: "a write from inside the VPC, denied unless it comes through the VPC or its \
                   endpoint",
            clause: both_keys,
            placed_in: Some(CONFINED_VPC),
            address: Some(SOURCE_ADDRESS),
            status: 200,
        },
        // A clause over the ENDPOINT key alone: a request that travelled no VPC path at all
        // carries no value for it and the deny is decided from that absence, while for a run
        // placed in a VPC this emulator knows the VPC and not the endpoint a call traversed, so
        // the statement stays undecided and refuses nothing.
        Row {
            case: "a write from outside any VPC, denied unless it comes through the endpoint",
            clause: not_the_endpoint.clone(),
            placed_in: None,
            address: None,
            status: 403,
        },
        Row {
            case: "a write from inside the VPC, denied unless it comes through the endpoint",
            clause: not_the_endpoint,
            placed_in: Some(CONFINED_VPC),
            address: Some(SOURCE_ADDRESS),
            status: 200,
        },
    ]
}

/// RULE: the VPC-path keys are answered for every request this service serves, so a `Deny`
/// written over one of them decides — a write from outside the VPC the policy names is refused,
/// and the one made by a run placed inside it is served.
#[tokio::test]
async fn a_policy_over_the_vpc_path_keys_decides_every_write() {
    for (index, row) in rows("ignored").into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let name = format!("vpc-confined-{index}");
        bucket(&router, &name).await;
        let attached = put_bucket_policy(&router, &name, &denied_unless(&name, &row.clause)).await;
        assert_eq!(
            attached.status,
            204,
            "case {:?}: the policy must be attached, got {} with body {:?}",
            row.case,
            attached.status,
            text(&attached)
        );
        if let Some(vpc_id) = row.placed_in {
            placed_in_vpc(&engine, vpc_id, row.address);
        }

        let answer = write_object(&router, &name).await;
        assert_eq!(
            answer.status, row.status,
            "case {:?}: expected HTTP {}, got {} with body {:?}",
            row.case,
            row.status,
            answer.status,
            text(&answer)
        );
        if row.status == 403 {
            assert_eq!(
                answer.error_code(),
                ACCESS_DENIED,
                "case {:?}: expected the {ACCESS_DENIED:?} code, got {:?}",
                row.case,
                answer.error_code()
            );
        }
    }
}
