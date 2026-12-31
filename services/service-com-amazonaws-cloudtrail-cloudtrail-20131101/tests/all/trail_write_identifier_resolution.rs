// SPDX-License-Identifier: CC0-1.0

//! WHICH trail a write resolves its identifier to, and when that resolution finds none.
//!
//! THE RULE UNDER TEST: an operation that changes a trail "must be called from the Region
//! in which the trail was created; otherwise, an InvalidHomeRegionException exception is
//! thrown" (the model doc of the trail writes, e.g. `smithy_query` query="doc"
//! shape="PutEventSelectors"), which refuses every write whose identifier RESOLVES to a
//! trail another Region homes with the Region to call again in
//! (`tests/all/home_region_refusal_wording.rs` pins that wording and spans the
//! operations). That refusal is what this suite bounds from the other side: an identifier
//! that resolves NO trail is `TrailNotFoundException` — so neither refusal swallows the
//! other.
//!
//! What decides which of the two a cross-Region write gets is what the CALLED Region
//! resolves, which is the trails created there plus the shadow copy of every trail applying
//! to all Regions: a trail ARN carries a Region, so it names the trail of that name created
//! in THAT Region — and names it from another Region only where that trail reaches there,
//! which a single-Region trail never does; a bare name carries no Region, so it names the
//! trail of that name the called Region can address, which beyond its home Region is only
//! the shadow copy of a trail applying to all Regions.
//!
//! The rows span that class along what the rule generalises over: the operation (the two
//! whose not-found refusals state different subjects — a trail's ARN and its bare name),
//! the identifier form, the Region the call is made from, whether the account homes a
//! trail of the name at all and, if so, where, and whether that trail reaches the called
//! Region (`tests/all/trail_write_region_visibility.rs` holds that half of the rule across
//! every trail write).
//!
//! Every case goes over the wire through the shared harness (`tests/all/emulator.rs`).

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, READ_WRITE_TYPE_VALUES, TEMPLATE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;

use super::emulator::Emulator;

/// The status CloudTrail answers a not-found trail with on this awsJson1_1 API, where the
/// model annotates `@httpError(404)` (`state::TRAIL_NOT_FOUND_STATUS`).
const NOT_FOUND_STATUS: u16 = 400;

/// The bucket every trail in this suite delivers into.
const BUCKET: &str = "write-resolution-bucket";

/// WHICH trail a not-found refusal names: the operations that take the member as a trail
/// NAME to look up state the name, the ones that resolve it to one Region's trail in
/// order to drive it state that trail's fully-qualified ARN
/// (`tests/all/trail_not_found_identifier_echo.rs` holds that rule for both families).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Name,
    Arn,
}

/// One trail write: its name, the subject its not-found refusal states, and an otherwise
/// well-formed body addressing the trail `identifier` names.
type TrailWrite = (&'static str, Subject, fn(&str) -> Value);

/// The two writes this issue was recorded for, one of each not-found subject, so a refusal
/// that states the trail is asserted in both spellings.
const TRAIL_WRITES: &[TrailWrite] = &[
    ("PutEventSelectors", Subject::Arn, |identifier| {
        json!({
            "TrailName": identifier,
            "EventSelectors": [{ "ReadWriteType": READ_WRITE_TYPE_VALUES[0] }],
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
];

/// Create `name` in `region` over the wire, applying to all Regions when `multi_region`
/// is set, and hand back the ARN the service minted.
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

/// An identifier that resolves no trail at all is refused as a trail that does not exist —
/// a name no Region homes, an ARN pinning a Region that homes none, and a single-Region
/// trail homed elsewhere by either form of its identifier — while an identifier that DOES
/// resolve a trail the called Region does not home, which is a multi-Region trail's shadow
/// copy there, is refused with that trail's home Region.
#[tokio::test]
async fn an_identifier_no_trail_answers_to_is_refused_as_not_found() {
    // The Region a trail of the name under test is homed in, and a third Region that
    // homes none, so an ARN can pin a Region the trail is not in.
    let home_region = "us-west-2";
    let empty_region = "eu-west-1";
    let away_region = "us-east-1";
    // A multi-Region trail, so the away Region holds its shadow copy and a write made
    // there addresses a trail it may not drive.
    let name = "reaching-every-region";
    // A single-Region trail homed beside it, which no other Region holds under a bare name
    // and which its own ARN names from everywhere.
    let single_region_name = "homed-in-one-region";

    let emulator = Emulator::new();
    let arn = create_trail(&emulator, home_region, name, true).await;
    let single_region_arn = create_trail(&emulator, home_region, single_region_name, false).await;

    for (operation, subject, body) in TRAIL_WRITES {
        // (the case, the Region the call is made in, the identifier as the request
        // writes it, the refusal it answers)
        let cases: [(&str, &str, String, Refusal); 7] = [
            (
                "a bare name no Region homes",
                away_region,
                "no-trail-of-this-name".to_string(),
                Refusal::NotFound {
                    name: "no-trail-of-this-name".to_string(),
                    arn: trail_arn(away_region, "no-trail-of-this-name"),
                },
            ),
            (
                "a trail ARN no Region homes",
                away_region,
                trail_arn(empty_region, "no-trail-of-this-name"),
                Refusal::NotFound {
                    name: "no-trail-of-this-name".to_string(),
                    arn: trail_arn(empty_region, "no-trail-of-this-name"),
                },
            ),
            (
                "an ARN pinning a Region that homes no trail of this name",
                away_region,
                trail_arn(empty_region, name),
                Refusal::NotFound {
                    name: name.to_string(),
                    arn: trail_arn(empty_region, name),
                },
            ),
            (
                "the bare name of a trail the account homes elsewhere",
                away_region,
                name.to_string(),
                Refusal::HomeRegion,
            ),
            (
                "the home-Region ARN of that trail, called from elsewhere",
                away_region,
                arn.clone(),
                Refusal::HomeRegion,
            ),
            (
                "the bare name of a single-Region trail homed elsewhere",
                away_region,
                single_region_name.to_string(),
                Refusal::NotFound {
                    name: single_region_name.to_string(),
                    arn: trail_arn(away_region, single_region_name),
                },
            ),
            (
                "the home-Region ARN of a single-Region trail, called from elsewhere",
                away_region,
                single_region_arn.clone(),
                Refusal::NotFound {
                    name: single_region_name.to_string(),
                    arn: single_region_arn.clone(),
                },
            ),
        ];

        for (case, called_region, identifier, refusal) in cases {
            let case = format!("{operation} with {case} from {called_region}");
            let reply = emulator
                .call_in(operation, called_region, &body(&identifier))
                .await;
            let want = match &refusal {
                Refusal::NotFound { name, arn } => {
                    reply.expect_error(&case, NOT_FOUND_STATUS, "TrailNotFoundException");
                    match subject {
                        Subject::Name => unknown_trail(name),
                        Subject::Arn => unknown_trail(arn),
                    }
                }
                Refusal::HomeRegion => {
                    reply.expect_error(&case, 400, "InvalidHomeRegionException");
                    home_region_message(called_region, home_region)
                }
            };
            assert_eq!(
                reply.message(),
                want,
                "case {case}: expected {want:?}, got {:?}",
                reply.body
            );
        }

        // None of those refusals wrote anything: the same call, made in the trail's own
        // Region, is served — by the bare name and by the ARN alike, for the trail that
        // reaches every Region and for the one homed in this Region only.
        for (form, identifier, expected) in [
            ("a bare name", name.to_string(), arn.clone()),
            ("its ARN", arn.clone(), arn.clone()),
            (
                "the single-Region trail's bare name",
                single_region_name.to_string(),
                single_region_arn.clone(),
            ),
            (
                "the single-Region trail's ARN",
                single_region_arn.clone(),
                single_region_arn.clone(),
            ),
        ] {
            let served = emulator
                .call_in(operation, home_region, &body(&identifier))
                .await;
            assert_eq!(
                served
                    .expect_ok(&format!("{operation} by {form} in {home_region}"))
                    .get("TrailARN"),
                Some(&json!(expected)),
                "case {operation} by {form} in {home_region}: expected the trail the \
                 identifier names, got {served:?}"
            );
        }
    }
}

/// Which refusal a row expects, with what a not-found one states the trail by.
enum Refusal {
    /// `TrailNotFoundException`, naming the trail by the subject the operation states:
    /// the bare `name` the identifier resolved to, or the `arn` in the Region it
    /// addressed.
    NotFound { name: String, arn: String },
    /// `InvalidHomeRegionException`, naming the Region pair and nothing else.
    HomeRegion,
}
