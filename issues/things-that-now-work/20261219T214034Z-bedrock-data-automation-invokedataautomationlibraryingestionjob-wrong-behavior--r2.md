Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 9076298553cea7381166cb77b895c879f2562125

# An INLINE ingestion payload is never checked against the job's operationType, so a mismatched submission reports COMPLETED, ingests nothing, and still gives its library the entity type

_Filed: 2026-12-19T21:40:34Z_
_Operation: InvokeDataAutomationLibraryIngestionJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9076298553cea7381166cb77b895c879f2562125`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`InvokeDataAutomationLibraryIngestionJob` resolves what a job ingests through `crate::state::ingested_payload::resolve`, which is handed the submission's `operationType`. For the `s3Object` arm that `operationType` is honoured: `payload_of_document` refuses a document whose `InlinePayload` arm is not the one the job's `operationType` performs, so the job is stored `Unreadable` and settles into `FAILED` with an `errorType`/`errorMessage`. For the `inlinePayload` arm the parameter is ignored entirely — the payload is stored `Applied` whatever arm it carries.

So a submission with `operationType=UPSERT` and `inlinePayload={"deleteEntitiesInfo":{...}}` (nothing in the model ties the two members together, so the constraint walk ahead of the handler cannot refuse it) is accepted, and then:

* `ingests_a_payload()` answers true, so once the span elapses `status_at` reports `COMPLETED` with no `errorType`/`errorMessage` — although the entity fold's `match (operation_type, payload)` falls into its `_ => {}` arm and applies NOTHING, so `ListDataAutomationLibraryEntities` and `GetDataAutomationLibraryEntity` see no entity at all;
* `populates` in the handler is `operation_type == UPSERT && ingests_a_payload()`, which is true, so `record_library_entity_type` gives the library the submitted `entityType` with `ingestionJobCount` counting this job — a type with nowhere to resolve an entity.

That is exactly the outcome the crate's own text says cannot happen, and exactly the outcome the S3 arm is tested to produce instead. This is NOT the already-fixed S3-sourced issue (20261209T202155Z-…-wrong-behavior): that one was about an `s3Object` job folding nothing; the fix routed the object arm through `payload_of_document` and left the inline arm unguarded.

A second symptom of the same arm handling, in the same handler: `resolve` states that a submission carrying BOTH arms ingests the inline one, while `ingestion_locations::submitted_locations` pushes a `Read` location whenever `s3_object` is present — so such a submission is refused 400 'Invalid input parameter provided.' over an object the job would never read, against that function's own doc.

## Evidence

The inline arm ignores `operation_type` — `src/state/ingested_payload.rs:202-210`:
```
pub async fn resolve(
    callback: &EmbeddedEmulator,
    region: &str,
    input_configuration: &InputConfiguration,
    operation_type: &str,
) -> IngestedPayload {
    if let Some(payload) = input_configuration.inline_payload.as_ref() {
        return IngestedPayload::Applied(payload.clone());
    }
```
while the object arm enforces it — `src/state/ingested_payload.rs:276-287`:
```
    match (*arm, operation_type) {
        (UPSERT_MEMBER, UPSERT_OPERATION) => { ... }
        (DELETE_MEMBER, DELETE_OPERATION) => { ... }
        (arm, operation_type) => Err(format!(
            "it carries \"{arm}\", which is not the payload an operationType of \
             \"{operation_type}\" performs"
        )),
```

The status the crate says such a job can never reach — `src/state/library_ingestion.rs:45-49`:
```
/// A job reaches it only if the payload it ingests is one this store resolved
/// ([`super::ingested_payload`]); one whose source could not be read as a payload ingested
/// nothing and reaches [`INGESTION_JOB_FAILED`] instead, so this status is never a success
/// claimed for work that left the library unchanged.
pub const INGESTION_JOB_COMPLETED: &str = "COMPLETED";
```
and `status_at` reaches it on `ingests_a_payload()` alone — `src/state/library_ingestion.rs:205-213`:
```
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if now < self.completes_at { INGESTION_JOB_IN_PROGRESS }
        else if self.ingests_a_payload() { INGESTION_JOB_COMPLETED }
        else { INGESTION_JOB_FAILED }
```

The fold's own doc states the rule the inline arm breaks — `src/state/library_entities.rs:208-211`:
```
/// ... A job whose source could not be read
/// as a payload applies nothing — and never reaches the completed status this fold selects on
/// either. Neither does a payload arm that is not the one its `operationType` performs — an
/// upsert job carrying a delete payload describes no upsert.
```
and its match silently drops the mismatched pair — `src/state/library_entities.rs:219-245`:
```
    match (job.operation_type.as_str(), payload) {
        (UPSERT_OPERATION, InlinePayload::upsertEntitiesInfo(entries)) => { ... }
        (DELETE_OPERATION, InlinePayload::deleteEntitiesInfo(info)) => { ... }
        _ => {}
    }
```

The library is still given the type — `src/ops/invoke_data_automation_library_ingestion_job.rs:375-376` and `:387-389`:
```
        let populates = record.operation_type == crate::state::library_entity_types::UPSERT_OPERATION
            && record.ingests_a_payload();
...
        if populates {
            store.record_library_entity_type(&ingested_library, &ingested_type);
        }
```
against that list's stated rule — `src/state/library_entity_types.rs:6-9`:
```
//! RULE. A library holds an entity type from the moment the service has somewhere to resolve
//! entities of that type in it: the type [`PROVISIONED_ENTITY_TYPE`] the create stands every
//! library up with, plus every type an accepted `UPSERT` ingestion job has populated
//! ([`UPSERT_OPERATION`]) — one that has a payload to apply ...
```

Existing test coverage pins the OBJECT arm's answer for the identical payload mismatch, and nothing covers the inline one — `tests/all/library_entity_ingestion_from_s3.rs:601-609`, `:634-643`, `:665-671`:
```
/// RULE: a job whose source this service could not read as a payload ingests nothing, so it
/// reaches `FAILED` carrying the `errorType` and `errorMessage` saying why — never the
/// completed status — and gives its library no entity type ...
///  ... and a document carrying the arm
/// the job's `operationType` does not perform.
...
        (
            "an upsert document read by a delete job",
            upsert_document(vec![entry(Some("vocab-1"), "EN", None, &[("mockingbird", None)])]),
            "DELETE",
        ),
...
            string_at(&job, "jobStatus", case),
            state::library_ingestion::INGESTION_JOB_FAILED,
```
(`grep -n deleteEntitiesInfo tests/all/*.rs` shows every inline delete payload is submitted with `operationType=DELETE`; no test submits a mismatched inline pair.)

Second symptom — `src/state/ingested_payload.rs:194-196`:
```
/// ... A submission carrying BOTH arms ingests the
/// inline one: it is the payload the request itself states, and the object beside it describes
/// no second ingestion.
```
versus `src/state/ingestion_locations.rs:67-69` and `:78-80`:
```
/// A submission whose source is an `inlinePayload` carries its entities in the request
/// itself and so names no input location; ...
...
    if let Some(object) = input_configuration.s3_object.as_ref() {
        locations.push(SubmittedLocation::Read(object.s3_uri.as_str()));
    }
```

## Steps to Reproduce

1. Boot the emulator with Amazon S3 mounted on the same engine and create the output bucket; `PUT /data-automation-libraries/` to mint a `libraryArn`.
2. `PUT /data-automation-libraries/{libraryArn}/library-ingestion-jobs/` with `entityType=RECOGNIZED_PERSON` (a type a created library does not hold), `operationType=UPSERT`, `inputConfiguration={"inlinePayload":{"deleteEntitiesInfo":{"entityIds":["vocab-1"]}}}` and a valid `outputConfiguration` — observe 201 with a `jobArn`.
3. Wait out `INGESTION_JOB_SPAN` and `POST /data-automation-libraries/{libraryArn}/library-ingestion-jobs/{jobArn}`: `jobStatus` is `COMPLETED` with no `errorType`/`errorMessage`.
4. `POST /data-automation-libraries/{libraryArn}/entityType/RECOGNIZED_PERSON/entities/`: the page is empty — nothing was ingested or deleted.
5. `POST /data-automation-libraries/{libraryArn}/`: `entityTypes` now reports `RECOGNIZED_PERSON` with `ingestionJobCount` 1, although no entity of that type can ever be resolved.
6. Stage the SAME payload document as an S3 object and submit it as `inputConfiguration.s3Object` with `operationType=UPSERT`: that job settles into `FAILED` with `errorType` `ValidationException` and gives the library no type — the answer `tests/all/library_entity_ingestion_from_s3.rs:610` pins, and the opposite of step 3.
7. Separately, submit `inputConfiguration={"inlinePayload":{...valid upsert...},"s3Object":{"s3Uri":"s3://<bucket>/absent-key"}}`: the submission is refused 400 'Invalid input parameter provided.' over an object `resolve` states the job would never read.
