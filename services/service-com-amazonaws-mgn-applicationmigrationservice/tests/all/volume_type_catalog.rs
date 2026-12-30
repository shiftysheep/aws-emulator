// SPDX-License-Identifier: CC0-1.0

//! Every value the refreshed upstream model declares for `VolumeType`, end to end over
//! HTTP: `UpdateLaunchConfigurationDefaults` and `GetLaunchConfigurationDefaults`.
//!
//! The rules under test:
//!
//! * For a member whose target is a modelled enumeration, the values the model declares
//!   for it are exactly what the service accepts: EVERY value of the catalog is stored as
//!   the request named it and reported unchanged by a later read, on every member that
//!   targets that enumeration — here `smallVolumeConfiguration.volumeType` and
//!   `largeVolumeConfiguration.volumeType` alike — and a value outside the catalog never
//!   reaches the operation, so it stores nothing.
//! * A value of the catalog is no special case of the values beside it: it carries the
//!   sibling members the model documents for it (`iops`, `throughput`,
//!   `volumeInitializationRate`, `deleteOnTermination`) at each published bound of their
//!   ranges, and the read reports the whole configuration the write stored.
//!
//! The catalog here is the generated `ops::types::VOLUME_TYPE_VALUES` constant, rendered
//! from the enumeration shape itself, so a model refresh that declares a further value
//! widens these cases instead of leaving the new value untested.
//!
//! Nothing in this service registers a source server (in AWS the replication agent does,
//! and that protocol is not part of this API), so the server is seeded straight into the
//! store — the seeding and the id are `launch_configuration_defaults.rs`'s.
//!
//! The harness (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Map, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::ops::types::{
    DELETE_ON_TERMINATION_VALUES, VOLUME_TYPE_VALUES,
};

use crate::application_lifecycle::{error_code, Mgn};
use crate::launch_configuration_defaults::{seed_source_servers, server_id};

/// The operations under test, as the model binds them
/// (`smithy_query(query="operation",operation="UpdateLaunchConfigurationDefaults")`).
const UPDATE: &str = "UpdateLaunchConfigurationDefaults";
const GET: &str = "GetLaunchConfigurationDefaults";

/// Every member of the record whose target is the model's
/// `SourceServerVolumeConfiguration` — so every member `VolumeType` is reached through
/// (`smithy_query(query="operation",operation="UpdateLaunchConfigurationDefaults")`).
const CONFIGURATION_MEMBERS: [&str; 2] = ["smallVolumeConfiguration", "largeVolumeConfiguration"];

/// The code MGN's front end refuses a value outside a modelled enumeration with: the
/// front end's own code rather than a shape of this model, as `request_body_validation.rs`
/// pins.
const BAD_REQUEST: &str = "BadRequestException";

/// The published bounds of `iops`, lower then upper
/// (`smithy_query(query="shape",shape="SourceServerVolumeConfiguration")`: `Iops`
/// `@range` 100..80000).
const IOPS_BOUNDS: [i64; 2] = [100, 80_000];

/// The published bounds of `throughput`, likewise (`Throughput` `@range` 125..2000).
const THROUGHPUT_BOUNDS: [i64; 2] = [125, 2_000];

/// The published bounds of `volumeInitializationRate`, likewise
/// (`VolumeInitializationRate` `@range` 100..300).
const INITIALIZATION_RATE_BOUNDS: [i64; 2] = [100, 300];

/// The volume types the model documents `iops` for, as that member's own documentation
/// names them (`smithy_query(query="shape",shape="SourceServerVolumeConfiguration")` →
/// `iops`: "Provisioned IOPS, for io1, io2, io2a, gp3 and gp3a volumes").
const IOPS_VOLUME_TYPES: [&str; 5] = ["io1", "io2", "io2a", "gp3", "gp3a"];

/// The volume types the model documents `throughput` for, likewise (→ `throughput`:
/// "Throughput in MiB/s, for gp3 and gp3a volumes only").
const THROUGHPUT_VOLUME_TYPES: [&str; 2] = ["gp3", "gp3a"];

/// The configurations one volume type spans: the type alone, and the type beside every
/// sibling member the model documents for it, at each published bound of their ranges.
fn configurations_of(volume_type: &str) -> Vec<(String, Value)> {
    let mut rows = vec![(
        format!("{volume_type} alone"),
        json!({ "volumeType": volume_type }),
    )];
    for (index, bound) in ["the lower bound", "the upper bound"].into_iter().enumerate() {
        let mut configuration = Map::new();
        configuration.insert("volumeType".to_string(), json!(volume_type));
        if IOPS_VOLUME_TYPES.contains(&volume_type) {
            configuration.insert("iops".to_string(), json!(IOPS_BOUNDS[index]));
        }
        if THROUGHPUT_VOLUME_TYPES.contains(&volume_type) {
            configuration.insert("throughput".to_string(), json!(THROUGHPUT_BOUNDS[index]));
        }
        configuration.insert(
            "volumeInitializationRate".to_string(),
            json!(INITIALIZATION_RATE_BOUNDS[index]),
        );
        configuration.insert(
            "deleteOnTermination".to_string(),
            json!(DELETE_ON_TERMINATION_VALUES[index % DELETE_ON_TERMINATION_VALUES.len()]),
        );
        rows.push((
            format!("{volume_type} with every documented sibling at {bound} of its range"),
            Value::Object(configuration),
        ));
    }
    rows
}

/// Every value of the model's `VolumeType` catalog is stored by the update and reported
/// unchanged by the read, on each member that targets the enumeration, whichever sibling
/// members ride with it.
#[tokio::test]
async fn every_declared_volume_type_round_trips_on_both_configuration_members() {
    assert!(
        !VOLUME_TYPE_VALUES.is_empty(),
        "the model declares no VolumeType values, so there is nothing to round-trip"
    );
    // The sibling tables above are written out from the members' documentation; every
    // type they name has to be one the catalog holds, or they have drifted from it.
    for named in IOPS_VOLUME_TYPES.iter().chain(THROUGHPUT_VOLUME_TYPES.iter()) {
        assert!(
            VOLUME_TYPE_VALUES.contains(named),
            "the sibling tables name {named:?}, which the model's catalog does not hold, got \
             {VOLUME_TYPE_VALUES:?}"
        );
    }

    let mgn = Mgn::new();
    mgn.initialize().await;
    seed_source_servers(&mgn, 1);
    let id = server_id(0);

    for member in CONFIGURATION_MEMBERS {
        for volume_type in VOLUME_TYPE_VALUES {
            for (row, configuration) in configurations_of(volume_type) {
                let case = format!("{member}: {row}");
                let mut request = json!({"sourceServerID": id, "smallVolumeMaxSize": 500});
                request[member] = configuration.clone();

                let (status, written) = mgn.call(UPDATE, &request).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: {UPDATE} expected 200, got {status} with {written:?}"
                );
                assert_eq!(
                    &written[member], &configuration,
                    "case {case:?}: the update must answer the configuration it stored, got {:?}",
                    written[member]
                );

                let (status, read_back) = mgn.call(GET, &json!({"sourceServerID": id})).await;
                assert_eq!(
                    (status, &read_back[member]),
                    (200, &configuration),
                    "case {case:?}: the read must report what the update stored, got {status} \
                     with {read_back:?}"
                );
            }
        }
    }
}

/// Values outside the model's `VolumeType` catalog: EBS volume types this API's
/// enumeration does not declare, a near miss of each form the catalog carries, the
/// catalog's own values in the wrong case (the enumeration is case sensitive) and no value
/// at all.
fn off_catalog_volume_types() -> Vec<String> {
    let mut rows = vec![
        "gp4".to_string(),
        "io3".to_string(),
        "gp3b".to_string(),
        "io1a".to_string(),
        " gp3".to_string(),
        String::new(),
    ];
    for volume_type in VOLUME_TYPE_VALUES {
        rows.push(volume_type.to_uppercase());
    }
    rows
}

/// A `volumeType` outside the catalog is refused at the request boundary with HTTP 400
/// `BadRequestException`, and leaves the defaults the last accepted update wrote.
#[tokio::test]
async fn a_volume_type_outside_the_catalog_is_refused_and_writes_nothing() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    seed_source_servers(&mgn, 1);
    let id = server_id(0);

    // What the server holds before any refusal: the catalog's first value, accepted.
    let accepted = json!({ "volumeType": VOLUME_TYPE_VALUES[0] });
    let (status, written) = mgn
        .call(
            UPDATE,
            &json!({
                "sourceServerID": id,
                "smallVolumeMaxSize": 32,
                "smallVolumeConfiguration": accepted,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the accepted update expected 200, got {status} with {written:?}"
    );

    for member in CONFIGURATION_MEMBERS {
        for volume_type in off_catalog_volume_types() {
            let case = format!("{member} = {volume_type:?}");
            let mut request = json!({"sourceServerID": id, "smallVolumeMaxSize": 64});
            request[member] = json!({ "volumeType": volume_type });

            let (status, answer) = mgn.call(UPDATE, &request).await;
            assert_eq!(
                (status, error_code(&answer)),
                (400, BAD_REQUEST),
                "case {case:?}: a value outside the modelled catalog must be refused with 400 \
                 {BAD_REQUEST}, got {status} with {answer:?}"
            );
        }
    }

    let (status, read_back) = mgn.call(GET, &json!({"sourceServerID": id})).await;
    assert_eq!(
        (
            status,
            &read_back["smallVolumeConfiguration"],
            read_back["smallVolumeMaxSize"].as_i64()
        ),
        (200, &accepted, Some(32)),
        "the refused updates must write nothing: the read must still report the accepted one, \
         got {status} with {read_back:?}"
    );
    assert!(
        read_back["largeVolumeConfiguration"].is_null(),
        "the refused updates must write nothing on the member they named, got {read_back:?}"
    );
}
