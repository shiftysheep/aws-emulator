Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Commit: 128d4382840b1b1fb62c054a5efbfa8287646bbc

# PutSnapshotBlock's constraint walk judges Checksum before Progress, reversing the input-shape order its sibling and its own test pin

_Filed: 2026-12-15T13:40:32Z_
_Operation: PutSnapshotBlock | Class: error-response_

> _Note: this issue was identified against the code base at commit `128d4382840b1b1fb62c054a5efbfa8287646bbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both `PutSnapshotBlock` and `CompleteSnapshot` take their header members off the request boundary (`skip_validation`) and re-run the framework's constraint walk inside the handler, so that a request breaking several constraints at once is reported in ONE envelope "as the boundary would have reported it". The crate states the ordering rule explicitly: the clauses appear "in the order the input shape declares them" (complete_snapshot.rs) / "in the order the input shape declares its members" (the test RULE that pins this very behaviour).

`CompleteSnapshot` honours that rule — its walk writes ChangedBlocksCount, Checksum, ChecksumAlgorithm, ChecksumAggregationMethod, exactly the member order of `CompleteSnapshotRequest`.

`PutSnapshotBlock` does not. `PutSnapshotBlockRequest` declares `Progress` BEFORE `Checksum`, but `header_constraint_refusal` writes `Checksum` first, then `Progress`, then `ChecksumAlgorithm`. The framework renders violations in the order they were accumulated (`into_violations` hands back the accumulated `Vec` and `envelope` joins the clauses in that order), so a request that violates both `Progress`'s modelled `@range 0..100` and `Checksum`'s modelled `@length`/`@pattern` reports the two clauses in the reverse order from the one the rule states and from the order the boundary's own shape walk would have produced. The existing test that pins the ordering rule only exercises the Checksum + ChecksumAlgorithm pair, which happens to be in shape order, so the one pair that exposes the divergence (`Progress` + `Checksum`) is untested.

The handler's walk order also does not match the only other order the crate states for this operation (`service.rs`'s absent-member order: Checksum, ChecksumAlgorithm, DataLength) — `Progress` is inserted between `Checksum` and `ChecksumAlgorithm`, so the walk follows neither the shape order nor that one.

## Evidence

The stated rule, in the sibling handler — services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs:387-390:
```
/// envelope it travels in differs. Every member is judged on the value the request
/// carried, in the order the input shape declares them, so an absent optional header
/// contributes nothing and a request breaking more than one constraint is reported as the
/// boundary would have reported it.
```
and it is obeyed there — complete_snapshot.rs:394-407 writes `CHANGED_BLOCKS_COUNT_SCHEMA`, then `CHECKSUM_SCHEMA`, then `CHECKSUM_ALGORITHM_WITH_VALUE_SET_SCHEMA`, then `CHECKSUM_AGGREGATION_METHOD_SCHEMA` — the member order of `CompleteSnapshotRequest`.

The same rule, pinned by this crate's own test — services/service-com-amazonaws-ebs-ebs/tests/all/judged_header_members_keep_their_modelled_form.rs:342-345:
```
/// RULE, applied where it is visible: the member joins the very walk its siblings are
/// judged in, so a request breaking its form AND another judged member's is reported in the
/// ONE envelope the boundary would have used, with a clause per rejected value in the order
/// the input shape declares its members.
```
(the test body, :351-379, only pairs `Checksum` with `ChecksumAlgorithm` — never `Progress` with `Checksum`.)

The code that breaks it — services/service-com-amazonaws-ebs-ebs/src/ops/put_snapshot_block.rs:445-456:
```
fn header_constraint_refusal(input: &PutSnapshotBlockInput) -> Option<String> {
    let mut validator = ValidatingSerializer::new();
    // Infallible: the validator accumulates violations instead of failing.
    let _ = validator.write_string(&crate::state::checksum::CHECKSUM_SCHEMA, &input.checksum);
    if let Some(progress) = input.progress {
        let _ = validator.write_integer(&PROGRESS_SCHEMA, progress);
    }
    let _ = validator.write_string(
        &crate::state::checksum_algorithm::CHECKSUM_ALGORITHM_SCHEMA,
        &input.checksum_algorithm,
    );
    ::aws_smithy_schema_server::envelope(&validator.into_violations())
}
```
Its own doc (:442-444) still claims boundary parity: "a member the service judges is worded exactly as one the boundary judges; only the envelope it travels in differs ... a request breaking more than one constraint is reported in the ONE envelope the boundary would have used."

The model's member order — smithy_query(query="shape", shape="com.amazonaws.ebs#PutSnapshotBlockRequest") reports members in this order: `SnapshotId`, `BlockIndex`, `BlockData`, `DataLength`, `Progress` (`"range": {"min": 0, "max": 100}`), `Checksum` (`"length": {"min": 0, "max": 64}, "pattern": "^[A-Za-z0-9+/=]+$"`), `ChecksumAlgorithm`. `Progress` precedes `Checksum`.

That accumulation order IS the reported order — vendor/smithy-schema-server/src/constraints.rs:785-787:
```
    pub fn into_violations(self) -> Vec<Violation> {
        self.violations
    }
```
and :1408-1413:
```
        n => {
            let clauses: Vec<String> = violations.iter().map(Violation::message).collect();
            Some(format!(
                "{n} validation errors detected: {}",
                clauses.join("; ")
            ))
```

Test coverage: judged_header_members_keep_their_modelled_form.rs:342 (`a_request_outside_two_judged_members_reports_both_in_one_envelope`) pins the rule but not the divergent pair; response_bodies_and_refusals.rs RULE 4 (:421) and RULE 9 (:1397) cover single-member refusals only.

## Steps to Reproduce

1. POST /snapshots with {"VolumeSize": 1} to mint a pending snapshot and note its SnapshotId.
2. PUT /snapshots/{SnapshotId}/blocks/0 with a 524288-byte body and the headers `x-amz-Data-Length: 524288`, `x-amz-Checksum-Algorithm: SHA256`, `x-amz-Progress: 150` (outside the modelled `@range 0..100`) and `x-amz-Checksum: not*a*checksum` (outside the modelled `@pattern ^[A-Za-z0-9+/=]+$`).
3. Read the 400 `ValidationException` Message: it reads `2 validation errors detected: Value 'not*a*checksum' at 'checksum' ...; Value '150' at 'progress' ...` — the `checksum` clause first.
4. Compare with the order `PutSnapshotBlockRequest` declares its members (smithy_query query="shape"): `Progress` precedes `Checksum`, so the rule stated at complete_snapshot.rs:388 and pinned at judged_header_members_keep_their_modelled_form.rs:344-345 requires the `progress` clause first.
5. Compare with the sibling: POST /snapshots/completion/{SnapshotId} with `x-amz-ChangedBlocksCount: -1` and `x-amz-Checksum-Algorithm: SHA 256` — CompleteSnapshot reports `changedBlocksCount` then `checksumAlgorithm`, i.e. its own shape order, confirming the two handlers apply different ordering rules for the same shared walk.
