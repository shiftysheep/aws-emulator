// SPDX-License-Identifier: CC0-1.0

//! The GLOBAL condition keys a direct signed call carries about its own CONNECTION, as a
//! bucket policy is decided against them.
//!
//! RULE: a request that reaches this emulator over SigV4 is a call the calling principal made
//! DIRECTLY, and its request context carries the global keys that describe that call —
//! "`aws:SourceIp` — the requester's IP address", "`aws:SecureTransport` — whether the
//! request was sent using SSL" and "`aws:ViaAWSService` — whether an AWS service makes a
//! request to another service on your behalf" — while carrying NO value for
//! "`aws:CalledVia`", which "is not present when the principal makes the request directly"
//! (AWS General Reference, *Global condition context keys*). This service therefore ANSWERS
//! all four for every request it decides: a clause over one of the first three is decided
//! against the request's own value, a clause asking whether one of them is PRESENT never
//! holds, and the same clause over `aws:CalledVia` holds. A key this service does not model is
//! a different thing: the statement naming one stays undecided, and this service does not let
//! an undecided `Deny` refuse — a refusal has to be grounded in a clause that could be decided
//! (`crate::service::authorization::deny_is_decided`).
//!
//! The decision under test is the one an explicit `Deny` in the BUCKET's own policy makes,
//! because that is the one statement that refuses the bucket owner itself — so a row's answer
//! is decided by its clause and by nothing else.
//!
//! The rows span what the rule generalises over: which key the clause names (each of the four,
//! and one this service does not model), the operator family (`Null`, the address operators,
//! `Bool`, a set comparison), whether the clause is negated, and the value compared against
//! (the one the request really carries, and another).

use serde_json::{json, Value};

use super::bucket_lifecycle::{create_bucket, put_bucket_policy, router, send, send_bytes};
use super::bucket_public_access_block::allow_public_access;

/// The bucket every row acts on, and the object it reads.
const BUCKET: &str = "connection-condition-keys";
const KEY: &str = "probe.txt";

/// The address a request carries when nothing forwarded it: the loopback host every
/// connection to this emulator is made from, which is what `aws:SourceIp` then answers.
const LOOPBACK: &str = "127.0.0.1";

/// Another network than the one the connection was made from.
const OTHER_NETWORK: &str = "198.51.100.0/24";

/// The class a refused read carries.
const ACCESS_DENIED: &str = "AccessDenied";

/// A one-statement document whose `Deny` of the object read stands under `condition`.
fn denying(condition: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "ConditionedDeny",
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            "Condition": condition,
        }],
    })
    .to_string()
}

/// RULE: the gate answers the three connection keys with the request's own values and answers
/// `aws:CalledVia` with none, so a clause over any of them is DECIDED.
#[tokio::test]
async fn a_bucket_policy_is_decided_against_the_keys_a_direct_call_carries() {
    // (case, the `Condition` the deny stands under, whether the read is refused)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "Null over the via-service key, asking whether the request carries one",
            json!({"Null": {"aws:ViaAWSService": "true"}}),
            false,
        ),
        (
            "Null over the via-service key, negated",
            json!({"Null": {"aws:ViaAWSService": "false"}}),
            true,
        ),
        (
            "no service made the call on the principal's behalf",
            json!({"Bool": {"aws:ViaAWSService": "false"}}),
            true,
        ),
        (
            "a service did make it, which is not what this request is",
            json!({"Bool": {"aws:ViaAWSService": "true"}}),
            false,
        ),
        (
            "Null over the called-via key, which a direct call carries none of",
            json!({"Null": {"aws:CalledVia": "true"}}),
            true,
        ),
        (
            "a plain comparison over the called-via key matches nothing",
            json!({"ForAnyValue:StringEquals": {"aws:CalledVia": "s3.amazonaws.com"}}),
            false,
        ),
        (
            "Null over the address key",
            json!({"Null": {"aws:SourceIp": "true"}}),
            false,
        ),
        (
            "the address the connection was made from",
            json!({"IpAddress": {"aws:SourceIp": format!("{LOOPBACK}/32")}}),
            true,
        ),
        (
            "another network than the one the connection was made from",
            json!({"IpAddress": {"aws:SourceIp": OTHER_NETWORK}}),
            false,
        ),
        (
            "Null over the transport key",
            json!({"Null": {"aws:SecureTransport": "true"}}),
            false,
        ),
        (
            "the transport the request really arrived over",
            json!({"Bool": {"aws:SecureTransport": "true"}}),
            true,
        ),
        (
            "the transport it did not arrive over",
            json!({"Bool": {"aws:SecureTransport": "false"}}),
            false,
        ),
        (
            // This service does not let an UNDECIDED deny refuse: a key it does not model
            // leaves the statement undecided, and a refusal is not grounded in a clause that
            // could not be decided (`authorization::deny_is_decided`). The organization PATHS
            // key is one such key — this gate answers which organization the account belongs
            // to, not where in that organization's hierarchy the account sits, so
            // `aws:PrincipalOrgPaths` is not in its published list.
            "a key this service does not model leaves the deny undecided, which refuses nothing",
            json!({"StringEquals": {"aws:PrincipalOrgPaths": "o-example/r-example/"}}),
            false,
        ),
    ];

    let router = router();
    let created = create_bucket(&router, BUCKET, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket every row reads must be created, got {}",
        created.status
    );
    // Every row's statement names the wildcard principal, which Block Public Access judges on
    // its own; this suite is about the condition keys, so the guardrail is lifted first.
    allow_public_access(&router, BUCKET).await;
    let stored = send_bytes(
        &router,
        "PUT",
        &format!("/{BUCKET}/{KEY}"),
        &[],
        b"payload",
    )
    .await;
    assert_eq!(
        stored.status, 200,
        "the object every row reads must be stored, got {}",
        stored.status
    );

    for (case, condition, denied) in rows {
        let put = put_bucket_policy(&router, BUCKET, &denying(condition)).await;
        assert_eq!(
            put.status,
            204,
            "case {case:?}: the document must be stored, got {} with {:?}",
            put.status,
            String::from_utf8_lossy(&put.body)
        );
        let read = send(&router, "GET", &format!("/{BUCKET}/{KEY}"), &[], "").await;
        let refused = read.status != 200;
        assert_eq!(
            refused,
            denied,
            "case {case:?}: expected denied={denied}, got {} with {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        if denied {
            let code = read.error_code();
            assert_eq!(
                code, ACCESS_DENIED,
                "case {case:?}: expected the refusal {ACCESS_DENIED}, got {code:?}"
            );
        }
    }
}
