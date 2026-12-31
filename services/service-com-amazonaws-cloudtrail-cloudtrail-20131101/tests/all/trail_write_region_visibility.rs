// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a trail write made outside the trail's home Region answers, driven end to
//! end over the wire through the shared harness (`tests/all/emulator.rs`).
//!
//! THE RULE UNDER TEST: a trail belongs to the Region it was created in, and an operation
//! that CHANGES one "must be called from the Region in which the trail was created". So
//! from a Region that is not the trail's home Region a write answers one of two refusals,
//! decided by whether the called Region RESOLVES the trail at all — a Region's CloudTrail
//! holds the trails created there plus the shadow copy of every multi-Region trail
//! ("whether the trail is created in the current Region or in all Regions",
//!   `smithy_query(query="doc",shape="CreateTrailRequest",member="IsMultiRegionTrail")`),
//! and nothing else:
//!
//! * the called Region resolves it — the shadow copy a MULTI-Region trail has there,
//!   reached by that trail's own ARN or by a bare name that Region homes no trail for — and
//!   the write is refused with `InvalidHomeRegionException`, "thrown when an operation
//!   is called on a trail from a Region other than the Region in which the trail was
//!   created" (`smithy_query(query="shape",shape="InvalidHomeRegionException")`,
//!   httpError 400), naming the Region to call again in;
//! * it resolves none — a SINGLE-Region trail, the default `IsMultiRegionTrail` creating "a
//!   trail only in the Region where you are signed in", which is no part of another Region's
//!   CloudTrail whether the identifier is a bare name or that trail's own ARN — and the
//!   write is refused with `TrailNotFoundException`, "thrown when the trail with the
//!   given name is not found", exactly as a read made there is refused
//!   (`tests/all/trail_region_isolation.rs`).
//!
//! The rows span what the rule generalises over: the trail's SCOPE (one Region, all
//! Regions), the OPERATION (every write the model gives both errors, `DeleteTrail`
//! included), the FORM the identifier is written in (a bare name, which carries no Region,
//! and the trail's home-Region ARN, which pins one), and the Region pair involved. The
//! recorded case — `StopLogging` by home-Region ARN, from a second Region, for a trail of
//! one Region — is one row of it.
//!
//! Each refusal is also asserted to be a NO-OP: the trail keeps logging through every
//! refused `StopLogging`, and the `StopLogging` made in its home Region afterwards stops
//! it.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, INSIGHT_TYPE_VALUES, READ_WRITE_TYPE_VALUES, TEMPLATE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;

use super::emulator::Emulator;

/// The status CloudTrail answers a not-found trail with on this awsJson1_1 API, where the
/// model annotates `@httpError(404)` (`state::TRAIL_NOT_FOUND_STATUS`).
const NOT_FOUND_STATUS: u16 = 400;

/// The bucket every trail in this suite delivers into.
const BUCKET: &str = "write-region-visibility-bucket";

/// WHICH trail a not-found refusal names: the operations that take the member as a trail
/// NAME to look up state the name, the ones that resolve the identifier to one Region's
/// trail in order to drive it state that trail's fully-qualified ARN
/// (`tests/all/trail_not_found_identifier_echo.rs` holds that rule for both families).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Name,
    Arn,
}

/// One row of [`TRAIL_WRITES`]: the operation, the subject its not-found refusal states,
/// and an otherwise well-formed body addressing the trail `identifier` names — so the
/// Region rule is what refuses it.
type TrailWrite = (&'static str, Subject, fn(&str) -> Value);

/// Every operation that CHANGES one trail and models both refusals (see this crate's
/// `OPERATIONS.md`). `DeleteTrail` is last, because the row that serves it at home removes
/// the trail the earlier rows address.
const TRAIL_WRITES: &[TrailWrite] = &[
    ("StopLogging", Subject::Arn, |identifier| {
        json!({ "Name": identifier })
    }),
    ("StartLogging", Subject::Arn, |identifier| {
        json!({ "Name": identifier })
    }),
    ("UpdateTrail", Subject::Arn, |identifier| {
        json!({ "Name": identifier, "S3KeyPrefix": "logs" })
    }),
    ("PutEventSelectors", Subject::Arn, |identifier| {
        json!({
            "TrailName": identifier,
            "EventSelectors": [{ "ReadWriteType": READ_WRITE_TYPE_VALUES[0] }],
        })
    }),
    ("PutInsightSelectors", Subject::Name, |identifier| {
        json!({
            "TrailName": identifier,
            "InsightSelectors": [{ "InsightType": INSIGHT_TYPE_VALUES[0] }],
        })
    }),
    ("PutEventConfiguration", Subject::Name, |identifier| {
        json!({
            "TrailName": identifier,
            "AggregationConfigurations": [{
                "Templates": [TEMPLATE_VALUES[0]],
                "EventCategory": EVENT_CATEGORY_AGGREGATION_VALUES[0],
            }],
        })
    }),
    ("DeleteTrail", Subject::Arn, |identifier| {
        json!({ "Name": identifier })
    }),
];

/// The refusal text a not-found names `subject` with.
fn unknown_trail(subject: &str) -> String {
    format!(
        "Unknown trail: {subject} for the user: {}",
        engine::emulator_account_id()
    )
}

/// The sentence the home-Region refusal carries: the Region the request was made in, then
/// the Region the trail was created in.
fn home_region_message(called_region: &str, home_region: &str) -> String {
    format!(
        "This operation is not supported in {called_region}. \
         Try the operation again in your home region, {home_region}."
    )
}

/// Create `name` in `region`, applying to all Regions when `multi_region` is set, and hand
/// back the ARN the service minted for it.
async fn create_trail(emulator: &Emulator, region: &str, name: &str, multi_region: bool) -> String {
    emulator
        .call_in(
            "CreateTrail",
            region,
            &json!({
                "Name": name,
                "S3BucketName": BUCKET,
                "IsMultiRegionTrail": multi_region,
            }),
        )
        .await
        .expect_ok(&format!("CreateTrail {name} in {region}"))
        .get("TrailARN")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Whether the trail `identifier` names reports itself as logging, read in `region`.
async fn is_logging(emulator: &Emulator, region: &str, identifier: &str) -> Value {
    let status = emulator
        .call_in("GetTrailStatus", region, &json!({ "Name": identifier }))
        .await;
    status
        .expect_ok(&format!("GetTrailStatus in {region}"))
        .get("IsLogging")
        .cloned()
        .unwrap_or(Value::Null)
}

/// RULE: every trail write made outside the home Region is refused — with the home Region
/// where the identifier resolves the trail (its own ARN, or a bare name under which the
/// called Region holds a multi-Region trail's shadow copy), and as an unknown trail where
/// it resolves none — and either refusal changes nothing.
#[tokio::test]
async fn a_trail_write_from_another_region_is_refused_by_what_that_region_holds() {
    // (the Region the trail is homed in, the Region the calls are made from)
    let region_pairs = [("us-west-2", "us-east-1"), ("ap-southeast-2", "eu-west-1")];

    for (home_region, away_region) in region_pairs {
        // (the case, whether the trail applies to all Regions, the trail's name)
        let scopes = [
            ("a single-Region trail", false, "homed-in-one-region"),
            ("a multi-Region trail", true, "reaching-every-region"),
        ];

        for (scope, multi_region, name) in scopes {
            let emulator = Emulator::new();
            let arn = create_trail(&emulator, home_region, name, multi_region).await;
            emulator
                .call_in("StartLogging", home_region, &json!({ "Name": name }))
                .await
                .expect_ok(&format!("StartLogging {name} in {home_region}"));

            // (the form, whether it is the trail's own ARN, the identifier as the request
            // writes it, the ARN a refusal that names one states — the ARN in the Region
            // the identifier addressed)
            let forms: [(&str, bool, String, String); 2] = [
                (
                    "a bare name",
                    false,
                    name.to_string(),
                    trail_arn(away_region, name),
                ),
                ("the home-Region ARN", true, arn.clone(), arn.clone()),
            ];

            for (form, _by_arn, identifier, addressed_arn) in forms {
                for (operation, subject, body) in TRAIL_WRITES {
                    let case = format!(
                        "{operation} by {form} from {away_region} for {scope} homed in \
                         {home_region}"
                    );
                    let reply = emulator
                        .call_in(operation, away_region, &body(&identifier))
                        .await;
                    let want = if multi_region {
                        reply.expect_error(&case, 400, "InvalidHomeRegionException");
                        home_region_message(away_region, home_region)
                    } else {
                        reply.expect_error(&case, NOT_FOUND_STATUS, "TrailNotFoundException");
                        match subject {
                            Subject::Name => unknown_trail(name),
                            Subject::Arn => unknown_trail(&addressed_arn),
                        }
                    };
                    assert_eq!(
                        reply.message(),
                        want,
                        "case {case}: expected {want:?}, got {:?}",
                        reply.body
                    );
                }

                // Every refusal above was a no-op: the trail is still logging, as the
                // `StopLogging` among them never reached it.
                let logging = is_logging(&emulator, home_region, name).await;
                assert_eq!(
                    logging,
                    json!(true),
                    "case {scope} by {form} from {away_region}: a refused write must leave \
                     the trail logging, got {logging:?}"
                );
            }

            // And the write refused from away is served in the trail's home Region: the
            // `StopLogging` the away Region could not make stops the trail here.
            emulator
                .call_in("StopLogging", home_region, &json!({ "Name": name }))
                .await
                .expect_ok(&format!("StopLogging {name} in {home_region}"));
            let logging = is_logging(&emulator, home_region, name).await;
            assert_eq!(
                logging,
                json!(false),
                "case {scope} homed in {home_region}: StopLogging in the home Region must \
                 stop the trail, got {logging:?}"
            );
        }
    }
}

/// RULE: a write addressed from another Region by a SINGLE-Region trail's own ARN resolves
/// no trail there and is refused as a trail that does not exist, and removes, moves and
/// configures nothing the home Region reports.
#[tokio::test]
async fn a_write_from_another_region_never_reaches_a_single_region_trail() {
    let home_region = "us-west-2";
    let away_region = "us-east-1";
    let name = "untouched-by-another-region";

    let emulator = Emulator::new();
    let arn = create_trail(&emulator, home_region, name, false).await;
    emulator
        .call_in("StartLogging", home_region, &json!({ "Name": name }))
        .await
        .expect_ok("StartLogging in the home Region");
    let before = emulator
        .call_in("GetTrail", home_region, &json!({ "Name": name }))
        .await
        .expect_ok("GetTrail before the refused writes")
        .clone();

    for (operation, subject, body) in TRAIL_WRITES {
        let case = format!("{operation} by ARN from {away_region}");
        let reply = emulator.call_in(operation, away_region, &body(&arn)).await;
        reply.expect_error(&case, NOT_FOUND_STATUS, "TrailNotFoundException");
        let want = match subject {
            Subject::Name => unknown_trail(name),
            Subject::Arn => unknown_trail(&arn),
        };
        assert_eq!(
            reply.message(),
            want,
            "case {case}: expected {want:?}, got {:?}",
            reply.body
        );
    }

    let after = emulator
        .call_in("GetTrail", home_region, &json!({ "Name": name }))
        .await;
    assert_eq!(
        after.expect_ok("GetTrail after the refused writes"),
        &before,
        "case writes from {away_region}: the trail must read back as it was, got {:?}",
        after.body
    );
    let logging = is_logging(&emulator, home_region, name).await;
    assert_eq!(
        logging,
        json!(true),
        "case writes from {away_region}: the trail must still be logging, got {logging:?}"
    );
}

/// RULE: a SINGLE-Region trail is no part of another Region's CloudTrail, so a write
/// addressed with its own ARN resolves nothing from every other Region and is refused there
/// as a trail that does not exist, while the same write made in the home Region by that same
/// ARN is served.
///
/// The rows differ along the Region the call is made from (four, in different Region groups)
/// and the operation (every trail write), with the trail's scope held at single-Region: the
/// class the recorded refusal names as an unknown trail.
#[tokio::test]
async fn a_single_region_trails_own_arn_resolves_no_trail_anywhere_else() {
    let home_region = "ap-southeast-2";
    let away_regions = ["us-east-1", "us-west-2", "eu-west-1", "ap-northeast-1"];
    let name = "addressed-by-its-own-arn";

    let emulator = Emulator::new();
    let arn = create_trail(&emulator, home_region, name, false).await;
    emulator
        .call_in("StartLogging", home_region, &json!({ "Name": name }))
        .await
        .expect_ok(&format!("StartLogging {name} in {home_region}"));

    for away_region in away_regions {
        for (operation, subject, body) in TRAIL_WRITES {
            let case = format!("{operation} by its own ARN from {away_region}");
            let reply = emulator.call_in(operation, away_region, &body(&arn)).await;
            reply.expect_error(&case, NOT_FOUND_STATUS, "TrailNotFoundException");
            let want = match subject {
                Subject::Name => unknown_trail(name),
                Subject::Arn => unknown_trail(&arn),
            };
            assert_eq!(
                reply.message(),
                want,
                "case {case}: expected {want:?}, got {:?}",
                reply.body
            );
        }

        // Each refusal was a no-op: the `StopLogging` and `DeleteTrail` among them never
        // reached the trail.
        let logging = is_logging(&emulator, home_region, name).await;
        assert_eq!(
            logging,
            json!(true),
            "case writes from {away_region}: a refused write leaves the trail logging, got \
             {logging:?}"
        );
    }

    // And the write every away Region refused is served in the trail's home Region, by that
    // very ARN.
    let served = emulator
        .call_in(
            "PutEventSelectors",
            home_region,
            &json!({
                "TrailName": arn,
                "EventSelectors": [{ "ReadWriteType": READ_WRITE_TYPE_VALUES[0] }],
            }),
        )
        .await;
    assert_eq!(
        served
            .expect_ok(&format!("PutEventSelectors by ARN in {home_region}"))
            .get("TrailARN"),
        Some(&json!(arn)),
        "case PutEventSelectors by ARN in {home_region}: expected the trail the ARN names, \
         got {served:?}"
    );
}
