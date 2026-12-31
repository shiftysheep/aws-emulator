// SPDX-License-Identifier: CC0-1.0

//! WHEN a `SYSTEM_DEFINED` cross-region inference profile came into being, read end to end
//! over the same `MultiServiceRouter` the emulator boots — against what the SAME catalogue
//! publishes as the launch of the model that profile routes.
//!
//! # The rule under test
//!
//! A cross-region inference profile is the capability turned on for ONE model, so the
//! instant it came into being belongs to that pair rather than being a day written out
//! beside it: **a profile's `createdAt` is the later of the day Amazon Bedrock began
//! publishing cross-region profiles and the model's own published launch instant — the
//! `modelLifecycle.startOfLifeTime` `GetFoundationModel` reports for that same model —
//! unless AWS turned the capability on for the model LATER than both, in which case the
//! catalogue publishes that one instant for the profile.** So a profile over a model
//! launched into an existing capability reports that model's launch, and a profile over a
//! model that predates the capability reports the capability's first day; a second
//! publication day written beside the model's own is a copy of one published fact, and the
//! copy is what drifts away from it.
//!
//! That the instants are never EARLIER than either bound, and that `updatedAt` is never
//! earlier than `createdAt`, is pinned by `published_routing_metadata.rs` and
//! `published_profile_names_and_instants.rs`; what is asserted here is the EQUALITY those
//! bounds leave open.
//!
//! # What the tables below generalise over
//!
//! The equality is asserted over EVERY profile the catalogue dates from its model, in every
//! geography the catalogue publishes (of three different sizes) and in a region belonging to
//! none. The pinned rows span the classes a publication instant falls into: a model launched
//! before the capability whose profile outlives the offering of the model, two models
//! launched into the capability (one of them a model the issue did not cite), a model AWS
//! turned the capability on for after its launch, and the profile the recorded listing pins
//! an instant of its own for.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{date_time_seconds, emulator, label, profile_model_id, Emulator, Reply, REGION};

/// `InferenceProfileType`'s value for a profile Amazon Bedrock defines
/// (`smithy_query(query="shape",shape="InferenceProfileType")`).
const SYSTEM_DEFINED: &str = "SYSTEM_DEFINED";

/// The day Amazon Bedrock began publishing cross-region inference profiles, read off the
/// catalogue so this suite's floor and the catalogue's cannot drift apart.
const CAPABILITY_FIRST_DAY: &str = bedrock::state::CROSS_REGION_PROFILES_PUBLISHED_AT;

/// `(case, region)` rows: one region of each geography the catalogue publishes, a second
/// region of one of them, and a region belonging to none.
const REGIONS: &[(&str, &str)] = &[
    ("a region of the us geography", REGION),
    ("another region of the us geography", "us-east-2"),
    ("a region of the eu geography", "eu-west-1"),
    ("a region of the apac geography", "ap-south-1"),
    ("a region of no geography", "sa-east-1"),
];

/// One profile of the US geography whose publication instant the table below pins.
struct Publication {
    /// What the row contributes: the class of publication instant it stands for.
    case: &'static str,
    /// The base model the profile routes, which its `inferenceProfileId` is built over.
    model_id: &'static str,
    /// The instant the profile reports where the rule does not give it: the turn-on AWS
    /// publishes for this profile, later than both the capability's first day and the
    /// model's own launch. `None` asks for the instant the rule gives — the later of those
    /// two — read through `GetFoundationModel`.
    turned_on_at: Option<&'static str>,
}

const PUBLICATIONS: &[Publication] = &[
    Publication {
        // Claude 3 Haiku launched well before cross-region inference was offered, and the
        // control plane offers the model no longer while its profile goes on being
        // published, so the capability's own first day is what the profile reports.
        case: "a model launched before the capability, offered no longer",
        model_id: "anthropic.claude-3-haiku-20240307-v1:0",
        turned_on_at: Some(CAPABILITY_FIRST_DAY),
    },
    Publication {
        case: "a model launched into the capability",
        model_id: "amazon.nova-pro-v1:0",
        turned_on_at: None,
    },
    Publication {
        // A row the issue did not cite, of another provider's line.
        case: "another model launched into the capability",
        model_id: "deepseek.v3-v1:0",
        turned_on_at: None,
    },
    Publication {
        // The Llama 3.1 line predates the capability and AWS turned cross-region routing on
        // for it later than the capability's first day, so the rule gives neither instant.
        case: "a model the capability was turned on for after its launch",
        model_id: "meta.llama3-1-8b-instruct-v1:0",
        turned_on_at: Some("2024-11-01T00:00:00Z"),
    },
    Publication {
        // The instant the recorded `ListInferenceProfiles` page reports as this profile's
        // `createdAt` — days after the model itself launched, at the time of day the record
        // was written.
        case: "the profile the recorded listing pins an instant of its own for",
        model_id: "meta.llama3-3-70b-instruct-v1:0",
        turned_on_at: Some("2024-12-17T19:17:00Z"),
    },
];

async fn list_published(emu: &Emulator, region: &str) -> Reply {
    // `typeEquals` is bound to the `type` query parameter
    // (`smithy_query(query="operation",operation="ListInferenceProfiles")`).
    emu.call_in_region(
        region,
        "GET",
        &format!("/inference-profiles?type={SYSTEM_DEFINED}"),
        None,
    )
    .await
}

async fn get_published(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "GET",
        &format!("/inference-profiles/{}", label(identifier)),
        None,
    )
    .await
}

async fn get_model(emu: &Emulator, region: &str, model_id: &str) -> Reply {
    emu.call_in_region(
        region,
        "GET",
        &format!("/foundation-models/{}", label(model_id)),
        None,
    )
    .await
}

fn summaries(case: &str, listing: &Reply) -> Vec<Value> {
    assert_eq!(
        listing.status, 200,
        "case {case:?}: ListInferenceProfiles must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    listing
        .get("inferenceProfileSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: inferenceProfileSummaries must be a present array, got {:?}",
                listing.body
            )
        })
}

fn text(row: &Value, member: &str) -> String {
    row.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The profile of `model_id` in the listing, or a panic naming what the listing did carry.
fn profile_of<'rows>(case: &str, rows: &'rows [Value], model_id: &str) -> &'rows Value {
    let profile_id = format!("us.{model_id}");
    rows.iter()
        .find(|row| text(row, "inferenceProfileId") == profile_id)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the published listing must carry {profile_id:?}, got {:?}",
                rows.iter()
                    .map(|row| text(row, "inferenceProfileId"))
                    .collect::<Vec<_>>()
            )
        })
}

/// Whether the catalogue publishes a turn-on instant of its OWN for the profile over
/// `model_id` — the one case the rule does not date the profile from its model.
fn states_its_own_turn_on(model_id: &str) -> bool {
    bedrock::state::CROSS_REGION_MODELS
        .iter()
        .any(|row| row.model_id == model_id && row.published_at.is_some())
}

/// The instant the catalogue publishes as `model_id`'s launch, or `None` when the control
/// plane offers the model no longer and so reports nothing about it.
async fn published_launch(emu: &Emulator, case: &str, region: &str, model_id: &str) -> Option<f64> {
    let read = get_model(emu, region, model_id).await;
    if read.status != 200 {
        return None;
    }
    let launched = read
        .get("modelDetails")
        .get("modelLifecycle")
        .and_then(|lifecycle| lifecycle.get("startOfLifeTime"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !launched.is_empty(),
        "case {case:?}: GetFoundationModel must report the launch of {model_id:?}, got {:?}",
        read.body
    );
    Some(date_time_seconds(case, &launched))
}

// ---------------------------------------------------------------------------------------
// Every profile the rule dates from its model reports that model's launch.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_profile_the_catalogue_states_no_turn_on_for_came_into_being_with_its_model() {
    let emu = emulator();
    let floor = date_time_seconds("the capability's first day", CAPABILITY_FIRST_DAY);
    // How many profiles the rule dated from the model's own launch rather than from the
    // capability's first day: a catalogue reporting one constant everywhere would satisfy
    // the equality for the second class alone and say nothing about the rule.
    let mut dated_from_their_model = 0_usize;

    for (region_case, region) in REGIONS {
        let listing = list_published(&emu, region).await;
        for summary in summaries(region_case, &listing) {
            let profile_id = text(&summary, "inferenceProfileId");
            let case = format!("{region_case} / {profile_id}");
            let model_id = profile_model_id(&text(&summary, "inferenceProfileArn"));
            if states_its_own_turn_on(&model_id) {
                // AWS turned the capability on for this model later than both bounds, and
                // publishes that instant itself; the pinned rows below assert it.
                continue;
            }
            let Some(launched_at) = published_launch(&emu, &case, region, &model_id).await else {
                // A profile outlives the offering of its model, and the catalogue reports
                // nothing about a model it offers no longer, so there is no published launch
                // to date this row from through an operation.
                continue;
            };
            let expected = launched_at.max(floor);
            let created = text(&summary, "createdAt");
            assert_eq!(
                date_time_seconds(&case, &created),
                expected,
                "case {case:?}: the capability was turned on for {model_id:?} at the later of \
                 {CAPABILITY_FIRST_DAY} and the model's own launch ({launched_at:?}), got \
                 {created:?}"
            );
            if expected > floor {
                dated_from_their_model += 1;
            }
        }
    }

    assert!(
        dated_from_their_model > 0,
        "case \"the whole catalogue\": a profile over a model launched into the capability is \
         dated from that model's launch, so these rows must cover more than the capability's \
         own first day, got {dated_from_their_model}"
    );
}

// ---------------------------------------------------------------------------------------
// The pinned rows, class by class.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_published_profile_reports_the_instant_the_capability_was_turned_on_for_its_model() {
    let emu = emulator();
    let floor = date_time_seconds("the capability's first day", CAPABILITY_FIRST_DAY);
    let listing = list_published(&emu, REGION).await;
    let rows = summaries("the us geography", &listing);

    for pinned in PUBLICATIONS {
        let case = pinned.case;
        let summary = profile_of(case, &rows, pinned.model_id);
        let created = text(summary, "createdAt");
        let expected = match pinned.turned_on_at {
            Some(stated) => date_time_seconds(case, stated),
            // The rule: the later of the capability's first day and the model's own launch,
            // as the SAME catalogue publishes that launch.
            None => published_launch(&emu, case, REGION, pinned.model_id)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the catalogue must publish the launch of {:?}, whose \
                         profile the rule dates from it",
                        pinned.model_id
                    )
                })
                .max(floor),
        };
        assert_eq!(
            date_time_seconds(case, &created),
            expected,
            "case {case:?}: the profile over {:?} came into being at {expected:?}, got \
             {created:?}",
            pinned.model_id
        );

        // One profile, one pair of instants: the read reports what the listing did.
        let profile_id = text(summary, "inferenceProfileId");
        let read = get_published(&emu, REGION, &profile_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetInferenceProfile must report {profile_id:?}, got {} {:?}",
            read.status, read.body
        );
        for member in ["createdAt", "updatedAt"] {
            assert_eq!(
                text(&read.body, member),
                text(summary, member),
                "case {case:?} / {member}: the read and the listing must report one value, \
                 got {:?} against {:?}",
                text(&read.body, member),
                text(summary, member)
            );
        }
    }
}
