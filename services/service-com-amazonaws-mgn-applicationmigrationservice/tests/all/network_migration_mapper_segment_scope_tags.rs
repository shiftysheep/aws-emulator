// SPDX-License-Identifier: CC0-1.0

//! `UpdateNetworkMigrationMapperSegment`, and what every later read of that segment reports,
//! end to end over HTTP.
//!
//! RULE under test: `scopeTags` is a SETTING of one mapper segment, so the map a caller last
//! wrote on a segment is the map every read of that segment answers — the update's own
//! response and `ListNetworkMigrationMapperSegments` alike. A request that omits the member
//! leaves the stored map as it was, a request that carries one replaces it whole, and a
//! segment nothing has scoped reports no map at all. A definition, an execution or a segment
//! the account holds no record of is refused with 404 `ResourceNotFoundException` rather than
//! updating nothing and answering success, and the segments of a run still in flight are no
//! segments to update.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and every write is read back
//! through the listing's own operation. The store is reached directly only to carry a stored
//! instant into the past — waiting for one would make the outcome depend on how fast the host
//! runs.
//!
//! The harness (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines; the
//! mapped-run and listing helpers are the ones `network_migration_mapper_segments.rs`
//! defines.

use serde_json::{json, Map, Value};

use crate::application_lifecycle::{error_code, Mgn};
use crate::network_migration_mapper_segments::{mapped_run, member, segments};
use crate::network_migration_mapping_start::{
    execution_id_of, staged_execution, start_mapping, uuid_shaped, START_MAPPING_SUCCESS,
};

/// The modelled `http.uri` of the operation this suite drives
/// (`smithy_query(query="operation",operation="UpdateNetworkMigrationMapperSegment")`),
/// without the leading slash the harness adds.
const UPDATE_SEGMENT: &str = "network-migration/UpdateNetworkMigrationMapperSegment";

/// The most pairs one `scopeTags` map carries. Source: the model's `ScopeTagsMap`
/// (`smithy_query(query="shape",shape="ScopeTagsMap")`, @length 0..40).
const MAX_SCOPE_TAGS: usize = 40;

/// `UpdateNetworkMigrationMapperSegment` for one segment, carrying `scope_tags` when the row
/// names a map and nothing beside the three ids when it does not.
async fn update_segment(
    mgn: &Mgn,
    definition_id: &str,
    execution_id: &str,
    segment_id: &str,
    scope_tags: Option<&Map<String, Value>>,
) -> (u16, Value) {
    let mut request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
        "segmentID": segment_id,
    });
    if let Some(scope_tags) = scope_tags {
        request["scopeTags"] = Value::Object(scope_tags.clone());
    }
    mgn.call(UPDATE_SEGMENT, &request).await
}

/// A `scopeTags` map of `count` pairs, each key and value in the form the model's
/// `ScopeTagKey`/`ScopeTagValue` admit, distinguished by `mark`.
fn scope_tags(mark: &str, count: usize) -> Map<String, Value> {
    (0..count)
        .map(|place| {
            (
                format!("scope:{mark}:{place}"),
                json!(format!("{mark}-value-{place}")),
            )
        })
        .collect()
}

/// The segment `segment_id` as the listing reports it.
async fn listed_segment(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    segment_id: &str,
) -> Value {
    let listed = segments(
        mgn,
        case,
        definition_id,
        execution_id,
        json!({"filters": {"segmentIDs": [segment_id]}}),
    )
    .await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: the filter names one segment, so the listing reports one, got {listed:?}"
    );
    listed[0].clone()
}

/// RULE: the scope tags a read of a segment reports are the map the last update set on it —
/// whatever that map holds, and whether the segment had one before or not.
///
/// The rows span what the rule generalises over: how many pairs the map holds (none, one, a
/// pair, and the most the modelled bound admits), whether it replaces a map already set, and
/// a request that omits the member altogether.
#[tokio::test]
async fn a_segments_scope_tags_are_the_map_the_last_update_set() {
    let case = "scope tags set on a translated segment";
    let mgn = Mgn::new();
    let (definition_id, execution_id, _) = mapped_run(
        &mgn,
        case,
        "mapper-segment-scope-tags",
        &["VSPHERE", "F5_BIGIP"],
    )
    .await;
    let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
    assert_eq!(
        listed.len(),
        2,
        "case {case:?}: the run translated one grouping per source, got {listed:?}"
    );
    let segment_id = member(case, &listed[0], "segmentID").to_string();
    let untouched_id = member(case, &listed[1], "segmentID").to_string();
    assert!(
        listed
            .iter()
            .all(|segment| segment["scopeTags"].is_null()),
        "case {case:?}: a segment nothing has scoped reports no map, got {listed:?}"
    );

    // Each row is applied in turn to the SAME segment, so a row also shows what the one
    // before it left: `expected` is the map every read must then report, absent for none.
    type Row = (&'static str, Option<Map<String, Value>>, Option<Map<String, Value>>);
    let rows: Vec<Row> = vec![
        (
            "one pair",
            Some(scope_tags("first", 1)),
            Some(scope_tags("first", 1)),
        ),
        (
            "a map of two, replacing the one already set",
            Some(scope_tags("second", 2)),
            Some(scope_tags("second", 2)),
        ),
        (
            "a request that omits the member",
            None,
            Some(scope_tags("second", 2)),
        ),
        (
            "the most pairs the modelled bound admits",
            Some(scope_tags("bound", MAX_SCOPE_TAGS)),
            Some(scope_tags("bound", MAX_SCOPE_TAGS)),
        ),
        ("an empty map", Some(Map::new()), None),
        (
            "a map set again after it was cleared",
            Some(scope_tags("again", 3)),
            Some(scope_tags("again", 3)),
        ),
    ];

    for (case, written, expected) in rows {
        let (status, updated) = update_segment(
            &mgn,
            &definition_id,
            &execution_id,
            &segment_id,
            written.as_ref(),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateNetworkMigrationMapperSegment expected 200, got {status} with \
             {updated:?}"
        );
        let expected_member = expected
            .clone()
            .map_or(Value::Null, Value::Object);
        assert_eq!(
            updated["scopeTags"], expected_member,
            "case {case:?}: the update must answer the scope tags the segment then carries, \
             got {updated:?}"
        );
        assert_eq!(
            updated["segmentID"].as_str(),
            Some(segment_id.as_str()),
            "case {case:?}: the update must answer the segment it was called for, got {updated:?}"
        );

        // Read back through the listing: the update and every later read answer one record.
        let read = listed_segment(&mgn, case, &definition_id, &execution_id, &segment_id).await;
        assert_eq!(
            read["scopeTags"], expected_member,
            "case {case:?}: the listing must report the scope tags the update set, got {read:?}"
        );
        assert_eq!(
            (
                read["name"].as_str(),
                read["logicalID"].as_str(),
                read["jobID"].as_str(),
            ),
            (
                updated["name"].as_str(),
                updated["logicalID"].as_str(),
                updated["jobID"].as_str(),
            ),
            "case {case:?}: the update must answer the very record the listing reports, got \
             {updated:?} for {read:?}"
        );

        // Only the segment the request named is touched.
        let other =
            listed_segment(&mgn, case, &definition_id, &execution_id, &untouched_id).await;
        assert!(
            other["scopeTags"].is_null(),
            "case {case:?}: a segment no update named keeps no map, got {other:?}"
        );
    }
}

/// RULE: an update naming a definition, an execution or a segment the account holds no record
/// of is refused with 404 `ResourceNotFoundException` naming the kind and the id that was
/// missing — the segments of a run still in flight included, which no run has translated yet.
#[tokio::test]
async fn the_update_refuses_ids_no_record_is_held_of() {
    let case = "refusals";
    let mgn = Mgn::new();
    let (definition_id, execution_id, _) =
        mapped_run(&mgn, case, "mapper-segment-scope-refusals", &["NSX"]).await;
    let listed = segments(&mgn, case, &definition_id, &execution_id, json!({})).await;
    let segment_id = member(case, &listed[0], "segmentID").to_string();

    // A second definition whose own execution has started no mapping run at all, so its
    // segments do not exist yet.
    let (status, created) = mgn
        .call(
            "network-migration/CreateNetworkMigrationDefinition",
            &json!({
                "name": "mapper-segment-scope-in-flight",
                "targetS3Configuration": {
                    "s3Bucket": "migration-artifacts",
                    "s3BucketOwner": crate::application_lifecycle::EMULATOR_ACCOUNT,
                },
                "targetNetwork": {"topology": "HUB_AND_SPOKE", "inboundCidr": "10.0.0.0/16"},
                "sourceConfigurations": [{
                    "sourceEnvironment": "NSX",
                    "sourceS3Configuration": {
                        "s3Bucket": "source-exports",
                        "s3BucketOwner": crate::application_lifecycle::EMULATOR_ACCOUNT,
                        "s3Key": "exports/in-flight.json",
                    },
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
         {created:?}"
    );
    let in_flight_definition = created["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no networkMigrationDefinitionID in {created:?}"))
        .to_string();
    let in_flight_execution = execution_id_of(
        case,
        &staged_execution(&mgn, case, &in_flight_definition).await,
    );
    let (status, started) =
        start_mapping(&mgn, &in_flight_definition, &in_flight_execution, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: the mapping start expected {START_MAPPING_SUCCESS}, got {status} with \
         {started:?}"
    );

    let unknown_definition = "nmd-zzzzzzzzzzzzzzzzz".to_string();
    let unknown_execution = uuid_shaped(0xbeef);
    let unknown_segment = uuid_shaped(0xfeed);
    let rows = [
        (
            "a definition no account holds",
            unknown_definition.clone(),
            execution_id.clone(),
            segment_id.clone(),
            "NetworkMigrationDefinition",
            unknown_definition.clone(),
        ),
        (
            "an execution no definition holds",
            definition_id.clone(),
            unknown_execution.clone(),
            segment_id.clone(),
            "NetworkMigrationExecution",
            unknown_execution.clone(),
        ),
        (
            "a segment no run translated",
            definition_id.clone(),
            execution_id.clone(),
            unknown_segment.clone(),
            "NetworkMigrationMapperSegment",
            unknown_segment.clone(),
        ),
        (
            "a segment of another execution's run",
            in_flight_definition.clone(),
            in_flight_execution.clone(),
            segment_id.clone(),
            "NetworkMigrationMapperSegment",
            segment_id.clone(),
        ),
    ];

    for (case, definition, execution, segment, resource_type, resource_id) in rows {
        let (status, body) = update_segment(
            &mgn,
            &definition,
            &execution,
            &segment,
            Some(&scope_tags("refused", 1)),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected a 404 ResourceNotFoundException, got {status} with {body:?}"
        );
        assert_eq!(
            (body["resourceType"].as_str(), body["message"].as_str()),
            (
                Some(resource_type),
                Some(format!("{resource_type} with Id: '{resource_id}' was not found").as_str()),
            ),
            "case {case:?}: the refusal must name the kind and the id that was missing, got \
             {body:?}"
        );
    }

    // A refused update leaves every segment exactly as it was.
    let read = listed_segment(&mgn, case, &definition_id, &execution_id, &segment_id).await;
    assert!(
        read["scopeTags"].is_null(),
        "case {case:?}: no refused update may scope a segment, got {read:?}"
    );
}
