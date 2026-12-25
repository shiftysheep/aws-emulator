Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.costandusagereportservice#AWSOrigamiServiceGatewayService
Issue-Commit: 8ef4d6c26144229692650bc754e9588d7f203b76

# Report deliveries are never handed over to the destination bucket's own reads: this service registers no owed object deliveries

_Filed: 2026-12-24T11:04:25Z_
_Operation: PutReportDefinition | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `8ef4d6c26144229692650bc754e9588d7f203b76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Accepting a `ReportDefinition` starts a delivery schedule, and when the clock makes a delivery due this service writes the report's manifest into the destination Amazon S3 bucket (`write_manifest`). But the ONLY thing that performs a due delivery is `crate::state::materialise_due_deliveries`, and that function has exactly three call sites, all of them handlers of THIS service (`DescribeReportDefinitions`, `ModifyReportDefinition`, `DeleteReportDefinition`).

The consumer of a Cost and Usage Report does not call this service at all — it reads the destination bucket. So for a client that creates a definition, lets the delivery span pass and then polls Amazon S3 for the manifest, no delivery is ever performed: the object is absent from `GetObject`, `HeadObject`, `ListObjects` and `ListObjectsV2` for as long as the client avoids calling a CUR operation, however far the clock has moved past the due instant. Whether the manifest is in the bucket is therefore decided by whether the client happened to make a CUR call, which is exactly what this crate's delivery module says it is not.

The engine already carries the hand-over the gap needs: `service_common::due_object_deliveries` is a register an owing service records its hand-over in and which Amazon S3's four read doors consult before they answer, and two other services on this engine (Firehose, Kinesis Analytics savepoints) record theirs in it. This crate records nothing in it — there is no `owing(`, no `OwedObjectDeliveries` impl anywhere under `src/` — so the delivery it already knows how to perform is unreachable from the read that needs it. The defect is the missing wiring of an existing helper, not a new delivery mechanism: `materialise_due_deliveries` already performs exactly what a hand-over would.

## Evidence

The rule this crate states for its own deliveries — services/service-com-amazonaws-costandusagereportservice-awsorigamiservicegatewayservice/src/state/delivery.rs:16-23:

```
//! WHEN a delivery happens is the CLOCK's, not a caller's: the operations that accept a
//! definition record the instant the next delivery falls due
//! ([`StoredReport::next_delivery_due`]) and [`materialise_due_deliveries`] performs
//! whatever that stored instant has already made due, against the clock of the emulator the
//! store belongs to
```

and delivery.rs:34-37, which states where the artifact ends up:

```
//! WHAT A DELIVERY WRITES is the report's MANIFEST ([`manifest`]), into the destination
//! bucket of the Amazon S3 service mounted on this same engine — an object that service's
//! own `GetObject` then serves, so the delivery this service reports as having succeeded is
//! one whose artifact really is in the bucket.
```

The code under those sentences: every call site of the performing pass is one of this service's own handlers — src/ops/describe_report_definitions.rs:180 `crate::state::materialise_due_deliveries(&*self.engine);`, src/ops/modify_report_definition.rs:190 (same line), src/ops/delete_report_definition.rs:183 (same line). A grep of `src/` for `owing|OwedObject` matches nothing, so nothing in this crate makes the pass reachable from a read of the destination bucket.

The shared register that exists for precisely this hand-over — services/common/src/due_object_deliveries.rs:12-24:

```
//! But the service that owes the hand-over is not the service the CONSUMER calls. A client that
//! reads delivered data calls Amazon S3 and nothing else — that is the whole point of a
//! destination bucket — so between its calls to the owing service there is nobody to
//! materialise what the clock has made due, and the consumer's read answers from whatever the
//! last call to that OTHER service happened to leave behind.
//!
//! This register closes that gap ... the owing service records how to hand over what it owes, and the
//! service that SERVES the consumer's read asks the register for it before it reads what the
//! store holds
```

The reads that consult it: services/service-com-amazonaws-s3-amazons3/src/ops/get_object.rs:353 `::service_common::due_object_deliveries::hand_over_due_objects(&*self.engine, ctx.callback()).await;` and the identical call in head_object.rs:459, list_objects.rs:324, list_objects_v2.rs:390. An owner that records its hand-over: services/service-com-amazonaws-firehose-firehose-20150804/src/state/delivery/owed_object_deliveries.rs:108-118 (`register.owing(OWED_DELIVERIES_OWNER, Arc::new(OwedBufferedDeliveries { .. }))`).

Test coverage: no suite in this crate reads the bucket without first making a CUR call, so the S3-only consumer is unpinned. tests/all/one_delivery_instant.rs:160-166 crosses the span and then calls `reported_last_delivery(..)` (a `DescribeReportDefinitions`) BEFORE `delivered_billing_period(..)` reads the manifest through `GetObject`; tests/all/owed_delivery_outlives_the_next_call.rs:3-11 likewise frames every row around "which call that next one is" among `DescribeReportDefinitions`, `ModifyReportDefinition` and `DeleteReportDefinition`.

## Steps to Reproduce

1. Mount this service and the Amazon S3 emulator on one shared `engine::InMemoryEngine`, and stop the emulator clock (`service_common::clock::stop`).
2. Create bucket `cur-dest` and put a bucket policy on it granting `billingreports.amazonaws.com` the delivery actions, so the destination grants the delivery.
3. Call `PutReportDefinition` with `ReportDefinition.ReportName="my-report"`, `S3Bucket="cur-dest"`, `S3Prefix="cur"`, `S3Region="us-east-1"` — HTTP 200, and the report's first delivery is now scheduled a `DELIVERY_INTERVAL` out.
4. Advance the emulator clock past `crate::state::DELIVERY_INTERVAL` (3s), so the delivery is due by the clock alone.
5. As the report's consumer would, call Amazon S3 `GetObject` on `cur-dest` key `cur/my-report/my-report-Manifest.json` (or `ListObjectsV2` on the bucket): the manifest is absent, and repeating the read any number of times after any further clock advance keeps it absent, because `hand_over_due_objects` finds no record for this service.
6. Now call any CUR operation — e.g. `DescribeReportDefinitions` — and repeat the identical `GetObject`: the manifest is served and the report reports `lastStatus: SUCCESS`, showing the artifact's presence in the bucket is decided by whether a CUR call was made rather than by the clock.
