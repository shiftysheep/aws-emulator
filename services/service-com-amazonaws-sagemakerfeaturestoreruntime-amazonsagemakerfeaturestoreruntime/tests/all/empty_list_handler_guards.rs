// SPDX-License-Identifier: CC0-1.0

//! What every operation of this data plane answers when it is reached with a request list
//! that carries NOTHING.
//!
//! RULE: every list member this service's requests carry is modelled with a minimum length
//! of one, so a handler reached with an empty one refuses the call with the modelled
//! `ValidationError` (HTTP 400) — or, where the member belongs to one element of a batch
//! whose other elements are served, reports that element's own `ValidationError` row —
//! instead of reporting a read, a write or an update that touched nothing as a success.
//! The refusal states the member the model names and the element shape it is a list of,
//! from this crate's ONE statement of the rule
//! (`crate::state::empty_list_refusal`), and leaves the store exactly as it was.
//!
//! The catalog of bounded lists is the model's own, read with
//! `smithy_query(query="operation", operation="BatchGetRecord,BatchWriteRecord,PutRecord,\
//! UpdateRecord,DeleteRecord,GetRecord")` and `smithy_query(query="shape",
//! shape="BatchGetRecordIdentifiers,BatchGetRecordIdentifier,RecordIdentifiers,FeatureNames,\
//! TargetStores,Record,BatchWriteRecordEntries")` on this crate's `smithy-model/`:
//!
//! ```text
//! BatchGetRecordRequest$Identifiers                        @length 1..100  of BatchGetRecordIdentifier
//! BatchGetRecordIdentifier$RecordIdentifiersValueAsString  @length 1..100  of ValueAsString
//! BatchGetRecordIdentifier$FeatureNames, GetRecord$FeatureNames  @length 1..  of FeatureName
//! BatchWriteRecordRequest$Entries                          @length 1..25   of BatchWriteRecordEntry
//! PutRecordRequest$Record, UpdateRecordRequest$Features    @length 1..     of FeatureValue
//! BatchWriteRecordEntry$Record                             @length 1..     of FeatureValue
//! Put/Update/DeleteRecord and BatchWriteRecordEntry $TargetStores  @length 1..2  of TargetStore
//! ```
//!
//! The empty `BatchGetRecord$Identifiers` the report was filed about is ONE row of the
//! table below. The rows differ along what the rule generalises over: which operation
//! carries the member, which member it is and what it is a list of, whether it sits at the
//! top of the request or inside one element of a batch, where in a batch the empty list
//! sits, whether the refusal belongs to the whole call or to one element of it, and whether
//! the list is empty or AT its modelled minimum of one — the neighbour that reaches the
//! work and does it.
//!
//! The framework's boundary validator refuses an empty list before any handler runs (the
//! wire behaviour `size_bound_statements` pins), so every row here calls the handler
//! DIRECTLY, over the same shared engine the router hands the service: that is where a
//! handler's own guard — and the single wording it states — is observable at all.

use std::sync::Arc;

use service_common::feature_store_groups::{
    FeatureDefinitionRecord, FeatureGroupDirectory, FeatureGroupRecord,
};
use smithy_server_runtime::{
    http, EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError,
    Service,
};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime as featurestore;

use featurestore::ops::batch_get_record::{
    BatchGetRecord, BatchGetRecordError, BatchGetRecordErrorModeled,
};
use featurestore::ops::batch_write_record::{
    BatchWriteRecord, BatchWriteRecordError, BatchWriteRecordErrorModeled,
};
use featurestore::ops::delete_record::{DeleteRecord, DeleteRecordError, DeleteRecordErrorModeled};
use featurestore::ops::get_record::{GetRecord, GetRecordError, GetRecordErrorModeled};
use featurestore::ops::put_record::{PutRecord, PutRecordError, PutRecordErrorModeled};
use featurestore::ops::types::{
    BatchGetRecordIdentifier, BatchGetRecordInput, BatchWriteRecordEntry, BatchWriteRecordInput,
    DeleteRecordInput, FeatureValue, GetRecordInput, PutRecordInput, UpdateRecordInput,
};
use featurestore::ops::update_record::{UpdateRecord, UpdateRecordError, UpdateRecordErrorModeled};
use featurestore::scaffolded::Scaffolded;
use featurestore::EmulatedService;

/// The feature group every row reads or writes, and the two feature names its definition
/// fixes.
const GROUP: &str = "customers";
const IDENTIFIER_FEATURE: &str = "record_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// A feature the group DECLARES beside the two its definition fixes, so a projection has a
/// name to ask for and a write has a value to change.
const LABEL_FEATURE: &str = "label";

/// A SECOND feature group, so a batch can carry a sound element beside the one whose list
/// is empty: every record identifier wanted from one group belongs to that group's own
/// element, so the two elements cannot name one group.
const OTHER_GROUP: &str = "sightings";

/// The record each group is seeded with, and the value its `label` is seeded with.
const RECORD: &str = "R1";
const OTHER_RECORD: &str = "S1";
const SEEDED_LABEL: &str = "original";

/// The event time the seeded record carries, far enough in the future that no row's read
/// finds it expired, and a LATER one for the rows that write over it or delete it.
const EVENT_TIME: &str = "2035-01-01T00:00:00Z";
const LATER_EVENT_TIME: &str = "2036-01-01T00:00:00Z";

/// The `label` each write at the modelled minimum leaves behind, so a row proves the work
/// was done rather than merely answered.
const WRITTEN_LABEL: &str = "written";
const UPDATED_LABEL: &str = "updated";
const BATCHED_LABEL: &str = "batched";

/// The wire error code every refusal below carries: the modelled `ValidationError`, which
/// is also the per-element `ErrorCode` a batch reports an element's own refusal with.
const VALIDATION_ERROR: &str = "ValidationError";

/// A booted emulator: ONE shared engine, this service mounted on a router for the callback
/// a handler is given, the two feature groups created, and one record seeded in each.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    service: EmulatedService<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    parts: http::request::Parts,
}

/// What one call answered, in the terms every row is judged in.
#[derive(Debug, Default)]
struct Answer {
    /// The modelled error the WHOLE call was refused with: its wire error code, its HTTP
    /// status and its `Message`.
    refusal: Option<(String, u16, String)>,
    /// The `ErrorCode` and `ErrorMessage` of each per-element row a batch reported.
    entry_errors: Vec<(String, String)>,
    /// How many records the call served.
    served: usize,
}

/// One row's call, as the handler it names takes it.
#[derive(Debug)]
enum Call {
    BatchGet(BatchGetRecordInput),
    Get(GetRecordInput),
    Put(PutRecordInput),
    Update(UpdateRecordInput),
    Delete(DeleteRecordInput),
    BatchWrite(BatchWriteRecordInput),
}

/// What the row expects of the answer.
#[derive(Debug)]
enum Expect {
    /// The WHOLE call is refused with the modelled `ValidationError` carrying this message,
    /// and nothing at all is served.
    Refused(&'static str),
    /// The element's own refusal: the call answers its success, reports one row per record
    /// identifier (or per entry) of the element the empty list belongs to with this message,
    /// and serves this many records from the elements beside it.
    ElementRefused(&'static str, usize),
    /// The list is AT its modelled minimum of one, so the call reaches the work: it answers
    /// its success, reports nothing, and serves this many records.
    Served(usize),
}

/// What the store must hold once the row's call has answered.
#[derive(Debug)]
enum After {
    /// The seeded record is still served, still carrying the value it was seeded with.
    Untouched,
    /// The seeded record is served and its `label` now carries this value.
    LabelIs(&'static str),
    /// The seeded record is no longer served.
    Gone,
}

/// One row of the table.
struct Row {
    case: &'static str,
    call: Call,
    expect: Expect,
    after: After,
}

/// One `FeatureDefinition` of a group's schema holding ONE value of `feature_type`.
fn scalar(name: &str, feature_type: &str) -> FeatureDefinitionRecord {
    FeatureDefinitionRecord {
        feature_name: name.to_owned(),
        feature_type: feature_type.to_owned(),
        collection_type: None,
    }
}

/// One `FeatureValue` whose value is in `ValueAsString`.
fn feature(name: &str, value: &str) -> FeatureValue {
    FeatureValue {
        feature_name: name.to_owned(),
        value_as_string: Some(value.to_owned()),
        value_as_string_list: None,
    }
}

/// A whole record of [`GROUP`]: the two features its definition fixes, plus the label.
fn a_record(identifier: &str, event_time: &str, label: &str) -> Vec<FeatureValue> {
    vec![
        feature(IDENTIFIER_FEATURE, identifier),
        feature(EVENT_TIME_FEATURE, event_time),
        feature(LABEL_FEATURE, label),
    ]
}

/// One `Identifiers` element: the feature group, the record identifiers it asks for, and
/// the projection when the row states one.
fn element(
    group: &str,
    identifiers: &[&str],
    feature_names: Option<&[&str]>,
) -> BatchGetRecordIdentifier {
    BatchGetRecordIdentifier {
        feature_group_name: group.to_owned(),
        record_identifiers_value_as_string: identifiers
            .iter()
            .map(|identifier| (*identifier).to_owned())
            .collect(),
        feature_names: feature_names
            .map(|names| names.iter().map(|name| (*name).to_owned()).collect()),
    }
}

/// The `TargetStores` a row states, as the input carries them.
fn stores(values: &[&str]) -> Option<Vec<String>> {
    Some(values.iter().map(|value| (*value).to_owned()).collect())
}

impl Emulator {
    async fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        let (parts, ()) = http::Request::builder()
            .method("POST")
            .uri("/BatchGetRecord")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "featurestore-runtime.sagemaker.us-east-1.amazonaws.com")
            .body(())
            .expect("a well-formed request")
            .into_parts();
        let emulator = Self {
            service: EmulatedService::new(Arc::clone(&engine)),
            engine,
            router,
            parts,
        };
        for group in [GROUP, OTHER_GROUP] {
            emulator.create_feature_group(group);
        }
        for (group, identifier) in [(GROUP, RECORD), (OTHER_GROUP, OTHER_RECORD)] {
            let seeded = emulator
                .call(&Call::Put(PutRecordInput {
                    feature_group_name: group.to_owned(),
                    record: a_record(identifier, EVENT_TIME, SEEDED_LABEL),
                    target_stores: None,
                    ttl_duration: None,
                }))
                .await;
            assert!(
                seeded.refusal.is_none(),
                "case \"seeding {group}/{identifier}\": expected PutRecord to succeed, got \
                 {seeded:?}"
            );
        }
        emulator
    }

    /// Create a feature group the way the SageMaker control plane's `CreateFeatureGroup`
    /// does: by registering its definition in the ONE shared feature-group directory this
    /// data plane resolves names against.
    fn create_feature_group(&self, name: &str) {
        self.engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: name.to_owned(),
                arn: format!(
                    "arn:aws:sagemaker:us-east-1:{}:feature-group/{name}",
                    engine::emulator_account_id()
                ),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                feature_definitions: vec![
                    scalar(IDENTIFIER_FEATURE, "String"),
                    scalar(EVENT_TIME_FEATURE, "String"),
                    scalar(LABEL_FEATURE, "String"),
                ],
                online_store_enabled: true,
                // Online-only groups: no offline store to replicate into.
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
    }

    /// The request metadata a handler reads, over the router that serves its callback.
    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(self.router.clone()),
        )
    }

    /// Drive one call through its own handler, holding the SAME engine the router does.
    async fn call(&self, call: &Call) -> Answer {
        let engine = || Arc::clone(&self.engine);
        match call {
            Call::BatchGet(input) => {
                match BatchGetRecord::new(engine())
                    .handle(input.clone(), &self.ctx())
                    .await
                {
                    Ok(output) => Answer {
                        refusal: None,
                        entry_errors: output
                            .errors
                            .iter()
                            .map(|error| {
                                (error.error_code.clone(), error.error_message.clone())
                            })
                            .collect(),
                        served: output.records.len(),
                    },
                    Err(error) => refused(&error, batch_get_message(&error)),
                }
            }
            Call::Get(input) => {
                match GetRecord::new(engine())
                    .handle(input.clone(), &self.ctx())
                    .await
                {
                    Ok(output) => Answer {
                        served: usize::from(output.record.is_some()),
                        ..Answer::default()
                    },
                    Err(error) => refused(&error, get_message(&error)),
                }
            }
            Call::Put(input) => {
                match PutRecord::new(engine())
                    .handle(input.clone(), &self.ctx())
                    .await
                {
                    Ok(_) => Answer::default(),
                    Err(error) => refused(&error, put_message(&error)),
                }
            }
            Call::Update(input) => {
                match UpdateRecord::new(engine())
                    .handle(input.clone(), &self.ctx())
                    .await
                {
                    Ok(_) => Answer::default(),
                    Err(error) => refused(&error, update_message(&error)),
                }
            }
            Call::Delete(input) => {
                match DeleteRecord::new(engine())
                    .handle(input.clone(), &self.ctx())
                    .await
                {
                    Ok(_) => Answer::default(),
                    Err(error) => refused(&error, delete_message(&error)),
                }
            }
            Call::BatchWrite(input) => {
                match BatchWriteRecord::new(engine())
                    .handle(input.clone(), &self.ctx())
                    .await
                {
                    Ok(output) => Answer {
                        refusal: None,
                        entry_errors: output
                            .errors
                            .iter()
                            .map(|error| {
                                (error.error_code.clone(), error.error_message.clone())
                            })
                            .collect(),
                        served: 0,
                    },
                    Err(error) => refused(&error, batch_write_message(&error)),
                }
            }
        }
    }

    /// The `label` the seeded record of [`GROUP`] carries now, or `None` when the record is
    /// no longer served — read back through the implemented single-record read.
    async fn seeded_label(&self) -> Option<String> {
        let answer = GetRecord::new(Arc::clone(&self.engine))
            .handle(
                GetRecordInput {
                    feature_group_name: GROUP.to_owned(),
                    record_identifier_value_as_string: RECORD.to_owned(),
                    feature_names: None,
                    expiration_time_response: None,
                },
                &self.ctx(),
            )
            .await;
        answer
            .ok()
            .and_then(|output| output.record)
            .and_then(|record| {
                record
                    .iter()
                    .find(|held| held.feature_name == LABEL_FEATURE)
                    .and_then(|held| held.value_as_string.clone())
            })
    }
}

/// The wire facts one refused call carries: the error code, the HTTP status and the
/// `Message`.
fn refused<E: OperationError>(error: &E, message: String) -> Answer {
    Answer {
        refusal: Some((error.shape_name().to_owned(), error.http_status(), message)),
        ..Answer::default()
    }
}

/// The `Message` each operation's modelled `ValidationError` carries. One reader per
/// operation, because each one has its own error channel.
fn batch_get_message(error: &BatchGetRecordError) -> String {
    match error {
        Scaffolded::Modeled(BatchGetRecordErrorModeled::ValidationError(refusal)) => {
            refusal.message.clone().unwrap_or_default()
        }
        other => format!("{other:?}"),
    }
}

fn get_message(error: &GetRecordError) -> String {
    match error {
        Scaffolded::Modeled(GetRecordErrorModeled::ValidationError(refusal)) => {
            refusal.message.clone().unwrap_or_default()
        }
        other => format!("{other:?}"),
    }
}

fn put_message(error: &PutRecordError) -> String {
    match error {
        Scaffolded::Modeled(PutRecordErrorModeled::ValidationError(refusal)) => {
            refusal.message.clone().unwrap_or_default()
        }
        other => format!("{other:?}"),
    }
}

fn update_message(error: &UpdateRecordError) -> String {
    match error {
        Scaffolded::Modeled(UpdateRecordErrorModeled::ValidationError(refusal)) => {
            refusal.message.clone().unwrap_or_default()
        }
        other => format!("{other:?}"),
    }
}

fn delete_message(error: &DeleteRecordError) -> String {
    match error {
        Scaffolded::Modeled(DeleteRecordErrorModeled::ValidationError(refusal)) => {
            refusal.message.clone().unwrap_or_default()
        }
        other => format!("{other:?}"),
    }
}

fn batch_write_message(error: &BatchWriteRecordError) -> String {
    match error {
        Scaffolded::Modeled(BatchWriteRecordErrorModeled::ValidationError(refusal)) => {
            refusal.message.clone().unwrap_or_default()
        }
        other => format!("{other:?}"),
    }
}

/// The refusals the rule states, one per bounded list member of this service's requests.
const NO_IDENTIFIERS: &str = "Identifiers must carry at least one BatchGetRecordIdentifier";
const NO_RECORD_IDENTIFIERS: &str =
    "RecordIdentifiersValueAsString must carry at least one ValueAsString";
const NO_FEATURE_NAMES: &str = "FeatureNames must carry at least one FeatureName";
const NO_ENTRIES: &str = "Entries must carry at least one BatchWriteRecordEntry";
const NO_FEATURE_VALUES: &str = "Record must carry at least one FeatureValue";
const NO_UPDATED_FEATURES: &str = "Features must carry at least one FeatureValue";
const NO_TARGET_STORES: &str = "TargetStores must carry at least one TargetStore";

fn rows() -> Vec<Row> {
    vec![
        // ---- BatchGetRecord$Identifiers: the list the report was filed about ----------
        Row {
            case: "BatchGetRecord with no identifiers at all",
            call: Call::BatchGet(BatchGetRecordInput {
                identifiers: Vec::new(),
                expiration_time_response: None,
            }),
            expect: Expect::Refused(NO_IDENTIFIERS),
            after: After::Untouched,
        },
        Row {
            case: "BatchGetRecord at the minimum: one element, one record identifier",
            call: Call::BatchGet(BatchGetRecordInput {
                identifiers: vec![element(GROUP, &[RECORD], None)],
                expiration_time_response: None,
            }),
            expect: Expect::Served(1),
            after: After::Untouched,
        },
        // ---- BatchGetRecordIdentifier$RecordIdentifiersValueAsString -----------------
        Row {
            case: "BatchGetRecord, its only element naming no record identifier",
            call: Call::BatchGet(BatchGetRecordInput {
                identifiers: vec![element(GROUP, &[], None)],
                expiration_time_response: None,
            }),
            expect: Expect::Refused(NO_RECORD_IDENTIFIERS),
            after: After::Untouched,
        },
        Row {
            // An element naming no record identifier has no `Errors` row it could be
            // reported in, so it fails the whole call: the sound element beside it serves
            // nothing either.
            case: "BatchGetRecord, the SECOND element naming no record identifier",
            call: Call::BatchGet(BatchGetRecordInput {
                identifiers: vec![
                    element(GROUP, &[RECORD], None),
                    element(OTHER_GROUP, &[], None),
                ],
                expiration_time_response: None,
            }),
            expect: Expect::Refused(NO_RECORD_IDENTIFIERS),
            after: After::Untouched,
        },
        // ---- FeatureNames, on the batch read and on the single-record read ------------
        Row {
            case: "BatchGetRecord, an element naming no feature",
            call: Call::BatchGet(BatchGetRecordInput {
                identifiers: vec![element(GROUP, &[RECORD], Some(&[]))],
                expiration_time_response: None,
            }),
            expect: Expect::ElementRefused(NO_FEATURE_NAMES, 0),
            after: After::Untouched,
        },
        Row {
            case: "BatchGetRecord, an element naming no feature beside a sound element",
            call: Call::BatchGet(BatchGetRecordInput {
                identifiers: vec![
                    element(GROUP, &[RECORD], Some(&[])),
                    element(OTHER_GROUP, &[OTHER_RECORD], None),
                ],
                expiration_time_response: None,
            }),
            expect: Expect::ElementRefused(NO_FEATURE_NAMES, 1),
            after: After::Untouched,
        },
        Row {
            case: "BatchGetRecord at the minimum: one feature name",
            call: Call::BatchGet(BatchGetRecordInput {
                identifiers: vec![element(GROUP, &[RECORD], Some(&[LABEL_FEATURE]))],
                expiration_time_response: None,
            }),
            expect: Expect::Served(1),
            after: After::Untouched,
        },
        Row {
            case: "GetRecord naming no feature",
            call: Call::Get(GetRecordInput {
                feature_group_name: GROUP.to_owned(),
                record_identifier_value_as_string: RECORD.to_owned(),
                feature_names: Some(Vec::new()),
                expiration_time_response: None,
            }),
            expect: Expect::Refused(NO_FEATURE_NAMES),
            after: After::Untouched,
        },
        Row {
            case: "GetRecord at the minimum: one feature name",
            call: Call::Get(GetRecordInput {
                feature_group_name: GROUP.to_owned(),
                record_identifier_value_as_string: RECORD.to_owned(),
                feature_names: Some(vec![LABEL_FEATURE.to_owned()]),
                expiration_time_response: None,
            }),
            expect: Expect::Served(1),
            after: After::Untouched,
        },
        // ---- PutRecord$Record and $TargetStores ---------------------------------------
        Row {
            case: "PutRecord carrying no feature values",
            call: Call::Put(PutRecordInput {
                feature_group_name: GROUP.to_owned(),
                record: Vec::new(),
                target_stores: None,
                ttl_duration: None,
            }),
            expect: Expect::Refused(NO_FEATURE_VALUES),
            after: After::Untouched,
        },
        Row {
            case: "PutRecord naming no target store",
            call: Call::Put(PutRecordInput {
                feature_group_name: GROUP.to_owned(),
                record: a_record(RECORD, LATER_EVENT_TIME, WRITTEN_LABEL),
                target_stores: stores(&[]),
                ttl_duration: None,
            }),
            expect: Expect::Refused(NO_TARGET_STORES),
            after: After::Untouched,
        },
        Row {
            case: "PutRecord at the minimum: one target store",
            call: Call::Put(PutRecordInput {
                feature_group_name: GROUP.to_owned(),
                record: a_record(RECORD, LATER_EVENT_TIME, WRITTEN_LABEL),
                target_stores: stores(&["OnlineStore"]),
                ttl_duration: None,
            }),
            expect: Expect::Served(0),
            after: After::LabelIs(WRITTEN_LABEL),
        },
        // ---- UpdateRecord$Features and $TargetStores ----------------------------------
        Row {
            case: "UpdateRecord carrying no features",
            call: Call::Update(UpdateRecordInput {
                feature_group_name: GROUP.to_owned(),
                record_identifier_value_as_string: RECORD.to_owned(),
                features: Vec::new(),
                target_stores: None,
                ttl_duration: None,
            }),
            expect: Expect::Refused(NO_UPDATED_FEATURES),
            after: After::Untouched,
        },
        Row {
            case: "UpdateRecord naming no target store",
            call: Call::Update(UpdateRecordInput {
                feature_group_name: GROUP.to_owned(),
                record_identifier_value_as_string: RECORD.to_owned(),
                features: vec![feature(LABEL_FEATURE, UPDATED_LABEL)],
                target_stores: stores(&[]),
                ttl_duration: None,
            }),
            expect: Expect::Refused(NO_TARGET_STORES),
            after: After::Untouched,
        },
        Row {
            case: "UpdateRecord at the minimum: one feature, one target store",
            call: Call::Update(UpdateRecordInput {
                feature_group_name: GROUP.to_owned(),
                record_identifier_value_as_string: RECORD.to_owned(),
                features: vec![feature(LABEL_FEATURE, UPDATED_LABEL)],
                target_stores: stores(&["OnlineStore"]),
                ttl_duration: None,
            }),
            expect: Expect::Served(0),
            after: After::LabelIs(UPDATED_LABEL),
        },
        // ---- DeleteRecord$TargetStores ------------------------------------------------
        Row {
            case: "DeleteRecord naming no target store",
            call: Call::Delete(DeleteRecordInput {
                feature_group_name: GROUP.to_owned(),
                record_identifier_value_as_string: RECORD.to_owned(),
                event_time: LATER_EVENT_TIME.to_owned(),
                target_stores: stores(&[]),
                deletion_mode: None,
            }),
            expect: Expect::Refused(NO_TARGET_STORES),
            after: After::Untouched,
        },
        Row {
            case: "DeleteRecord at the minimum: one target store",
            call: Call::Delete(DeleteRecordInput {
                feature_group_name: GROUP.to_owned(),
                record_identifier_value_as_string: RECORD.to_owned(),
                event_time: LATER_EVENT_TIME.to_owned(),
                target_stores: stores(&["OnlineStore"]),
                deletion_mode: None,
            }),
            expect: Expect::Served(0),
            after: After::Gone,
        },
        // ---- BatchWriteRecord$Entries and the members inside one entry -----------------
        Row {
            case: "BatchWriteRecord with no entries at all",
            call: Call::BatchWrite(BatchWriteRecordInput {
                entries: Vec::new(),
                ttl_duration: None,
            }),
            expect: Expect::Refused(NO_ENTRIES),
            after: After::Untouched,
        },
        Row {
            case: "BatchWriteRecord, an entry carrying no feature values",
            call: Call::BatchWrite(BatchWriteRecordInput {
                entries: vec![BatchWriteRecordEntry {
                    feature_group_name: GROUP.to_owned(),
                    record: Vec::new(),
                    target_stores: None,
                    ttl_duration: None,
                }],
                ttl_duration: None,
            }),
            expect: Expect::ElementRefused(NO_FEATURE_VALUES, 0),
            after: After::Untouched,
        },
        Row {
            case: "BatchWriteRecord, an entry naming no target store",
            call: Call::BatchWrite(BatchWriteRecordInput {
                entries: vec![BatchWriteRecordEntry {
                    feature_group_name: GROUP.to_owned(),
                    record: a_record(RECORD, LATER_EVENT_TIME, BATCHED_LABEL),
                    target_stores: stores(&[]),
                    ttl_duration: None,
                }],
                ttl_duration: None,
            }),
            expect: Expect::ElementRefused(NO_TARGET_STORES, 0),
            after: After::Untouched,
        },
        Row {
            case: "BatchWriteRecord at the minimum: one entry, one target store",
            call: Call::BatchWrite(BatchWriteRecordInput {
                entries: vec![BatchWriteRecordEntry {
                    feature_group_name: GROUP.to_owned(),
                    record: a_record(RECORD, LATER_EVENT_TIME, BATCHED_LABEL),
                    target_stores: stores(&["OnlineStore"]),
                    ttl_duration: None,
                }],
                ttl_duration: None,
            }),
            expect: Expect::Served(0),
            after: After::LabelIs(BATCHED_LABEL),
        },
    ]
}

/// Every row of the table, each against its own freshly seeded emulator so one row's write
/// is never read as another row's.
#[tokio::test]
async fn an_empty_bounded_list_is_refused_by_the_handler_that_reads_it() {
    for row in rows() {
        let emulator = Emulator::new().await;
        let case = row.case;
        let answer = emulator.call(&row.call).await;

        match row.expect {
            Expect::Refused(expected) => {
                let Some((code, status, message)) = answer.refusal.as_ref() else {
                    panic!(
                        "case {case:?}: expected the call to be refused with {expected:?}, got \
                         {answer:?}"
                    );
                };
                assert!(
                    code == VALIDATION_ERROR && *status == 400 && message == expected,
                    "case {case:?}: expected {VALIDATION_ERROR} (400) {expected:?}, got \
                     {code:?} ({status}) {message:?}"
                );
                assert!(
                    answer.entry_errors.is_empty() && answer.served == 0,
                    "case {case:?}: expected a refused call to serve and report nothing, got \
                     {answer:?}"
                );
            }
            Expect::ElementRefused(expected, served) => {
                assert!(
                    answer.refusal.is_none(),
                    "case {case:?}: expected the call to answer its success and report the \
                     element's own row, got {answer:?}"
                );
                assert!(
                    !answer.entry_errors.is_empty()
                        && answer.entry_errors.iter().all(|(code, message)| code
                            == VALIDATION_ERROR
                            && message == expected),
                    "case {case:?}: expected every reported row to carry {VALIDATION_ERROR} \
                     and {expected:?}, got {:?}",
                    answer.entry_errors
                );
                assert_eq!(
                    answer.served, served,
                    "case {case:?}: expected {served} records served beside the refused \
                     element, got {}",
                    answer.served
                );
            }
            Expect::Served(served) => {
                assert!(
                    answer.refusal.is_none() && answer.entry_errors.is_empty(),
                    "case {case:?}: expected a list at its modelled minimum to reach the work, \
                     got {answer:?}"
                );
                assert_eq!(
                    answer.served, served,
                    "case {case:?}: expected {served} records served, got {}",
                    answer.served
                );
            }
        }

        let label = emulator.seeded_label().await;
        let expected_label = match row.after {
            After::Untouched => Some(SEEDED_LABEL.to_owned()),
            After::LabelIs(value) => Some(value.to_owned()),
            After::Gone => None,
        };
        assert_eq!(
            label, expected_label,
            "case {case:?}: expected the seeded record's {LABEL_FEATURE} to be \
             {expected_label:?} afterwards, got {label:?}"
        );
    }
}

/// The crate's ONE statement of the rule, read directly: the wording every place above
/// answers, over the member names and element shapes the model declares.
///
/// The table is the model's own catalog (quoted in this file's header), and it is asserted
/// on a member no row above drives through a handler — `BatchWriteRecordEntry$Record`,
/// which the batch writer reads through the same preparation `PutRecord` does — as well as
/// on the ones it does.
#[test]
fn the_one_empty_list_statement_names_the_member_and_its_element_shape() {
    use featurestore::state::empty_list_refusal;

    let catalog = [
        ("Identifiers", "BatchGetRecordIdentifier"),
        ("RecordIdentifiersValueAsString", "ValueAsString"),
        ("FeatureNames", "FeatureName"),
        ("Entries", "BatchWriteRecordEntry"),
        ("Record", "FeatureValue"),
        ("Features", "FeatureValue"),
        ("TargetStores", "TargetStore"),
    ];

    for (member, element_shape) in catalog {
        let stated = empty_list_refusal(member, element_shape, 0);
        assert_eq!(
            stated,
            Some(format!("{member} must carry at least one {element_shape}")),
            "case {member:?}: expected the statement to name the member and its element \
             shape, got {stated:?}"
        );
        // A list that carries something is not held to the minimum, whatever its length.
        for len in [1_usize, 2, 25, 100] {
            let admitted = empty_list_refusal(member, element_shape, len);
            assert!(
                admitted.is_none(),
                "case {member:?} with {len} elements: expected the statement to admit it, got \
                 {admitted:?}"
            );
        }
    }
}
