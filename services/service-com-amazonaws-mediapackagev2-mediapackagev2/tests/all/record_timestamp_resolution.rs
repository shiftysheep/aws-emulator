// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is rendered at, driven end-to-end over
//! HTTP through the router the emulator boots, with the client from `channel_lifecycle.rs`.
//!
//! The rule under test, asserted over a TABLE of calls rather than over one recorded
//! response: every instant the SERVICE stamps a record with — a channel group's, a
//! channel's, an origin endpoint's and a harvest job's `CreatedAt` / `ModifiedAt`, and the
//! `ResetAt` a reset records — is reported as a WHOLE number of epoch seconds, carrying no
//! sub-second component. The members target the model's format-less `Timestamp`
//! (`smithy_query(query="operation", operation="CreateChannel,CreateOriginEndpoint")`
//! reports `CreatedAt`/`ModifiedAt` as `@required` members of `Timestamp`), which restJson1
//! renders as epoch seconds, and the service reports a whole number of them.
//!
//! The rows differ along what the rule generalises over: which resource is stamped (all
//! four), which KIND of call reports the instant (the create that stamps it, the update and
//! the reset that move it, the read that replays it, and the list projection that pages
//! it), and whether the instant sits at the top level of the answer or inside a list
//! element. One clock reads them all (`crate::state::now`), so every one of these calls is
//! a row of the same rule.
//!
//! The assertion is about the FORM of the number on the wire: a JSON number written with a
//! fractional part parses to a floating-point value, and one written as whole epoch seconds
//! parses to an unsigned integer, so `Value::is_u64` is what separates them. Nothing here
//! asserts WHICH instant was stamped: a clock reading differs on every run.

use serde_json::{json, Value};

use crate::channel_lifecycle::Emulator;
use crate::rejection_rule_and_negative_paths::{epoch_seconds_from_now, harvest_body};

/// The members this service STAMPS from its own clock, in every shape that carries them:
/// the two every resource and its list projection report, and the one a reset records.
/// A harvest job's `ScheduleConfiguration` window is NOT among them — those two instants
/// are the caller's own, echoed as submitted.
const STAMPED_MEMBERS: &[&str] = &["CreatedAt", "ModifiedAt", "ResetAt"];

/// Every stamped instant `body` carries, at any depth, as (path, value) pairs — so a list
/// page's `Items[i].CreatedAt` is collected beside a create's own `CreatedAt`.
fn stamped_instants(body: &Value, path: &str, found: &mut Vec<(String, Value)>) {
    match body {
        Value::Object(members) => {
            for (name, value) in members {
                let child = format!("{path}.{name}");
                if STAMPED_MEMBERS.contains(&name.as_str()) && !value.is_null() {
                    found.push((child.clone(), value.clone()));
                } else {
                    stamped_instants(value, &child, found);
                }
            }
        }
        Value::Array(elements) => {
            for (index, value) in elements.iter().enumerate() {
                stamped_instants(value, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// Assert that every stamped instant in one call's answer is a whole number of epoch
/// seconds, and that the answer carried at least one — a row that reports none would pass
/// the rule vacuously.
fn assert_whole_epoch_seconds(case: &str, body: &Value) {
    let mut found = Vec::new();
    stamped_instants(body, "$", &mut found);
    assert!(
        !found.is_empty(),
        "case {case:?}: expected the answer to report a stamped instant, got {body}"
    );
    for (path, value) in found {
        assert!(
            value.is_u64(),
            "case {case:?}: {path} must be a whole number of epoch seconds, got {value} in \
             {body}"
        );
    }
}

/// RULE — every instant the service stamps is reported as whole epoch seconds, by the write
/// that stamps it, the read that replays it and the list projection that pages it.
#[tokio::test]
async fn every_stamped_instant_is_reported_as_whole_epoch_seconds() {
    let emulator = Emulator::new();
    let group = "stamp-group";
    let channel = "stamp-channel";
    let endpoint = "stamp-endpoint";
    let manifest = "index";
    let job = "stamp-job";

    // One row per call that reports a stamped instant. Each is driven in order, because a
    // later row needs the resource an earlier one minted.
    let mut rows: Vec<(&str, Value)> = Vec::new();

    let (status, created_group) = emulator.create_group(group, json!({})).await;
    assert_eq!(
        status, 200,
        "CreateChannelGroup expected 200, got {status} {created_group}"
    );
    rows.push(("CreateChannelGroup", created_group));
    rows.push(("GetChannelGroup", emulator.get_group(group).await.1));
    rows.push((
        "UpdateChannelGroup",
        emulator
            .update_group(group, json!({"Description": "stamped"}), &[])
            .await
            .1,
    ));
    rows.push(("ListChannelGroups", emulator.list_groups("").await.1));

    let (status, created_channel) = emulator
        .create_channel(group, channel, json!({"InputType": "CMAF"}))
        .await;
    assert_eq!(
        status, 200,
        "CreateChannel expected 200, got {status} {created_channel}"
    );
    rows.push(("CreateChannel", created_channel));
    rows.push(("GetChannel", emulator.get_channel(group, channel).await.1));
    rows.push((
        "UpdateChannel",
        emulator
            .update_channel(group, channel, json!({"InputType": "CMAF"}), &[])
            .await
            .1,
    ));
    rows.push(("ListChannels", emulator.list_channels(group, "").await.1));
    rows.push((
        "ResetChannelState",
        emulator
            .call(
                "POST",
                &format!("/channelGroup/{group}/channel/{channel}/reset"),
                None,
            )
            .await
            .1,
    ));

    let endpoint_body = json!({
        "ContainerType": "TS",
        "HlsManifests": [{"ManifestName": manifest}],
    });
    let (status, created_endpoint) = emulator
        .create_endpoint(group, channel, endpoint, endpoint_body.clone())
        .await;
    assert_eq!(
        status, 200,
        "CreateOriginEndpoint expected 200, got {status} {created_endpoint}"
    );
    rows.push(("CreateOriginEndpoint", created_endpoint));
    rows.push((
        "GetOriginEndpoint",
        emulator.get_endpoint(group, channel, endpoint).await.1,
    ));
    rows.push((
        "UpdateOriginEndpoint",
        emulator
            .update_endpoint(group, channel, endpoint, endpoint_body, &[])
            .await
            .1,
    ));
    rows.push((
        "ListOriginEndpoints",
        emulator.list_endpoints(group, channel, "").await.1,
    ));
    rows.push((
        "ResetOriginEndpointState",
        emulator
            .call(
                "POST",
                &format!(
                    "/channelGroup/{group}/channel/{channel}/originEndpoint/{endpoint}/reset"
                ),
                None,
            )
            .await
            .1,
    ));

    // A harvest job stamps the same two instants, over a window the caller names: the
    // window's own instants are echoed, so only the stamped pair is under this rule.
    let collection =
        format!("/channelGroup/{group}/channel/{channel}/originEndpoint/{endpoint}/harvestJob");
    let start = epoch_seconds_from_now(60.0).ceil();
    let mut body = harvest_body(start, start + 3600.0, &[manifest]);
    body["HarvestJobName"] = json!(job);
    let (status, created_job) = emulator.call("POST", &collection, Some(body)).await;
    assert_eq!(
        status, 200,
        "CreateHarvestJob expected 200, got {status} {created_job}"
    );
    rows.push(("CreateHarvestJob", created_job));
    rows.push((
        "GetHarvestJob",
        emulator
            .call("GET", &format!("{collection}/{job}"), None)
            .await
            .1,
    ));
    rows.push((
        "ListHarvestJobs",
        emulator
            .call(
                "GET",
                &format!(
                    "/channelGroup/{group}/harvestJob?originEndpointName={endpoint}&\
                     maxResults=100"
                ),
                None,
            )
            .await
            .1,
    ));
    // `CancelHarvestJob` answers an empty 200, so the instant its write stamped is read
    // back through the job itself.
    let (status, cancelled) = emulator
        .call("PUT", &format!("{collection}/{job}"), None)
        .await;
    assert_eq!(
        status, 200,
        "CancelHarvestJob expected 200, got {status} {cancelled}"
    );
    rows.push((
        "GetHarvestJob after CancelHarvestJob",
        emulator
            .call("GET", &format!("{collection}/{job}"), None)
            .await
            .1,
    ));

    for (case, answer) in rows {
        assert_whole_epoch_seconds(case, &answer);
    }
}

/// RULE, stated as the invariant a client reads it through — the instant a write stamps is
/// the instant every later reader reports, byte for byte, and a record's modification
/// instant never goes BACKWARDS over a sequence of writes. The service's clock reports
/// whole seconds, so writes served inside one second report the SAME instant: the ordering
/// asserted is "never earlier", not "strictly later".
#[tokio::test]
async fn a_stamped_instant_is_replayed_unchanged_and_never_rewinds() {
    let emulator = Emulator::new();
    let group = "replay-group";
    let channel = "replay-channel";
    assert_eq!(emulator.create_group(group, json!({})).await.0, 200);
    let (status, created) = emulator.create_channel(group, channel, json!({})).await;
    assert_eq!(
        status, 200,
        "CreateChannel expected 200, got {status} {created}"
    );
    let created_at = created["CreatedAt"].clone();
    let mut previous = created["ModifiedAt"]
        .as_u64()
        .expect("a created channel reports ModifiedAt as whole epoch seconds");

    // Three writes in a row, each reported by the write itself, by the read and by the
    // list projection: the creation instant is frozen and the modification instant moves
    // forward or stands still.
    for round in 1..=3 {
        let case = format!("update {round} of 3");
        let (status, updated) = emulator
            .update_channel(
                group,
                channel,
                json!({"Description": format!("round {round}")}),
                &[],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateChannel expected 200, got {status} {updated}"
        );
        let modified = updated["ModifiedAt"]
            .as_u64()
            .unwrap_or_else(|| panic!("case {case:?}: expected whole epoch seconds, got {updated}"));
        assert!(
            modified >= previous,
            "case {case:?}: expected a modification instant at or after {previous}, got \
             {modified}"
        );
        assert_eq!(
            updated["CreatedAt"], created_at,
            "case {case:?}: an update must leave CreatedAt alone, got {updated}"
        );

        let (_, read) = emulator.get_channel(group, channel).await;
        assert_eq!(
            read["ModifiedAt"], updated["ModifiedAt"],
            "case {case:?}: the read must replay the write's instant, got {read}"
        );
        assert_eq!(
            read["CreatedAt"], created_at,
            "case {case:?}: the read must replay the creation instant, got {read}"
        );

        let (_, listed) = emulator.list_channels(group, "").await;
        let item = listed["Items"][0].clone();
        assert_eq!(
            item["ModifiedAt"], updated["ModifiedAt"],
            "case {case:?}: the list projection must replay the write's instant, got {listed}"
        );
        assert_eq!(
            item["CreatedAt"], created_at,
            "case {case:?}: the list projection must replay the creation instant, got {listed}"
        );
        previous = modified;
    }
}
