Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: f48cc3fb449121217109e25be7c2d1ae55f4944d

# A write nothing answered is recorded as written, so the export reports SUCCEEDED with a manifest for objects no store holds

_Filed: 2026-12-25T23:00:53Z_
_Operation: StartDomainExport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f48cc3fb449121217109e25be7c2d1ae55f4944d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`run_export` collapses two different answers into one `None`: "the data is in the bucket" and "nothing answered the write at all". The per-object write path returns `ExportFailure::refusing(...)` directly, and that helper answers `None` for a failure carrying no error code (`ObjectRead::Unanswered` — "an emulator assembled with no Amazon S3 to write into, or a call that could not be dispatched"), which is the SAME `None` the loop's successful fall-through returns.

The `StartDomainExport` handler then maps that `None` onto `ExportRunOutcome::Written`, whose own definition is "The data is in the bucket the export was pointed at". `StoredExport::settle` turns `Written` into `SUCCEEDED` and stamps `export_manifest` and `export_data_cutoff_time`, and `reported_items_count()` then publishes an `itemsCount` for it. So an export whose objects were never written — nothing established that any of them landed — is reported by `GetExport`/`ListExports` as a completed export, publishing an `exportManifest` name and a data cutoff for artifacts nothing wrote.

The crate contradicts itself here twice: `ExportFailure::refusing`'s own doc says a no-code failure "establishes nothing about the write, so nothing is recorded against the caller's export", and the module's own unit-test rule says such a failure "leaves the export with no failure to report" — while the handler records the strongest possible positive outcome for it. The machinery to record nothing already exists: `ExportRunOutcome::Running` is documented as "A run that has not answered yet leaves the export with no terminal status owed at all", and `settle`'s `Running` arm holds the export non-terminal, which is exactly the state this case belongs in. The handler simply has no way to tell the two `None`s apart because `run_export` returns `Option<ExportFailure>` for both.

## Evidence

The helper's own rule — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/domain_export_run.rs:171-174:
    /// Only a failure carrying NO code — an emulator assembled with no Amazon S3 to
    /// write into, or a call that could not be dispatched — establishes nothing about the write,
    /// so nothing is recorded against the caller's export and the gap is warned about
    /// instead.
and its implementation, domain_export_run.rs:196-205:
    ObjectRead::Unanswered => {
        ::tracing::warn!(... "nothing answered an export's write: this emulator has no Amazon S3 to write into, so no object was written");
        None
    }
The module's own unit-test rule restates it, domain_export_run.rs:704-708:
    /// RULE: ... and only a failure naming NO code at all (nothing answered
    /// the write) leaves the export with no failure to report.

That `None` is returned straight out of the write loop — domain_export_run.rs:442-444:
    if let Err(error) = write.send().await {
        return ExportFailure::refusing(&error, &destination.bucket, &object.key);
    }
while `run_export`'s own doc, domain_export_run.rs:393-395, declares the opposite meaning for `None`:
    /// Write `objects` into `destination` ... answering the failure the export carries when the store refused the write and `None` when the data is
    /// in the bucket.

The handler records it as written — services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:464-470:
        store.record_export_run_outcome(
            &export_arn,
            match refused.clone() {
                Some(failure) => crate::state::ExportRunOutcome::Refused(failure),
                None => crate::state::ExportRunOutcome::Written,
            },
        );
and `Written` means, state.rs:207-208:
    /// The data is in the bucket the export was pointed at.
    Written,
which state.rs:313-323 turns into the completed export:
    ExportRunOutcome::Written => {
        self.export_status = STATUS_SUCCEEDED.to_string();
        self.export_manifest = Some(self.reported_manifest_key());
        ...
        self.export_data_cutoff_time = Some(self.data_snapshot_at);
    }
The honest state already exists, state.rs:195-201/305-309:
    /// A run that has not answered yet leaves the export with no terminal status owed at all
    ...
    ExportRunOutcome::Running => {}

Test coverage: tests/all/export_failure_belongs_to_a_failed_export.rs:274-297 pins that an export whose run has not answered stays IN_PROGRESS and publishes nothing terminal (`assert_reports_nothing_terminal`), i.e. the state this case should land in; no test in tests/ exercises a write nothing answered (grep for `Unanswered`/`nothing answered` under tests/ returns no matches), so the collapsing is unpinned.

## Steps to Reproduce

1. Assemble a router that mounts only this service (as tests/all/domain_export_lifecycle.rs:129-134 `emulator_over` does: `router.register_service(EmulatedService::new(engine))`), so no Amazon S3 is reachable over the in-process transport.
2. Declare a domain and call `StartDomainExport` with `{"domainName": "<domain>", "s3Bucket": "any-bucket"}`.
3. Observe the warning from domain_export_run.rs:197-203 — "nothing answered an export's write ... so no object was written" — proving `ObjectRead::Unanswered` and that no object was stored.
4. Poll `GetExport` with the minted `exportArn` until the move schedule elapses (SUCCEEDED_SPAN).
5. Observe `exportStatus: "SUCCEEDED"`, a populated `exportManifest`, an `exportDataCutoffTime` and an `itemsCount` — a completed export reported for a write that the crate's own helper documents as establishing nothing, instead of the record staying in its non-terminal status as `ExportRunOutcome::Running` prescribes.
