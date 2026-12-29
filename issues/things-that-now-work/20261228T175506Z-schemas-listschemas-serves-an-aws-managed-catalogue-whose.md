Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-catalog-list-schemas
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-catalog-list-schemas
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|ListSchemas|2xx->2xx|$.Schemas[*]
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: 5af45fc593c005de9c8f1951d1d3fcc31f1c0813

# schemas ListSchemas serves an AWS-managed catalogue whose entries diverge from the published one (3 causes)

> _Note: this issue was identified against the code base at commit `5af45fc593c005de9c8f1951d1d3fcc31f1c0813`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
Replaying the recorded paging walk over the service-owned `aws.events` registry (fixture `schemas-catalog-list-schemas`, 219 ListSchemas steps) diverges on 61 clustered pages. Every step answers HTTP 200 with a well-formed `ListSchemasOutput`, so this is not a protocol or framing defect: the SchemaSummary VALUES the emulator seeds its AWS-managed catalogue with are not the ones AWS publishes. Three independent causes, each in a different part of the catalogue seed. This issue bundles 3 causes; all three must be closed before submitting.

Cause 1 of 3 — SchemaSummary.LastModified is a synthetic one-second ramp instead of each entry's publication instant.
AWS: Smithy: `SchemaSummary.LastModified` (`__timestampIso8601`, `timestampFormat: date-time`) — "The date and time that schema was modified". The model states no value, so: recorded behavior only. The recording shows every published entry carrying the instant of the publication that wrote IT — the instants fall in real publication windows (the `2026-07-08T18:0x–18:2x` re-publication of most sources, `2026-11-04T15:5x–16:2x` for the `AWSMcpEventviaCloudTrail` family, `2026-12-05T12:xx`/`2026-12-12T13:4x–14:1x` for re-published API-call entries, `2026-09-17T10:4x–11:0x` for the social-messaging source) and neighbouring entries of one source differ by minutes, not by one second.
Emulator: every entry the seed's publication table does not name reports `CATALOGUE_PUBLICATION_INSTANT` (`2019-12-01T01:00:00Z`) plus one second per position in the inventory walk, so a page reads as a strict +1s ramp. e.g. `aws.abuse@AWSAPICallviaCloudTrail` expected `2026-07-08T18:12:15Z`, got `2019-12-01T01:00:07Z`; the next entry `aws.abuse@AWSConsoleActionviaCloudTrail` expected `2026-07-08T18:07:18Z`, got `2019-12-01T01:00:08Z`; `aws.securityagent@AWSAPICallviaCloudTrail` expected `2026-07-08T18:12:03Z`, got `2019-12-01T01:27:25Z`. Only the ~20 entries named in the seeded publication table (aws.ec2/aws.autoscaling legacy spellings, the ec2fleet rows, a4b, acm, health, tag, social-messaging, cti-connect, arc-zonal-shift) match.
Why: `LastModified` is the member a client compares against its cached copy to decide whether to re-fetch a schema and the member it orders/filters the registry by. With the ramp, every entry looks seven years stale, entries re-published in different years are served in publication order of a walk AWS never made, and a client that re-fetches "everything modified since my last sync" either pulls the whole catalogue or nothing.
Fix: the AWS-managed catalogue seed data, not the handler — `managed_last_modified`'s fallback to `CataloguePass::Ordinal` in `services/service-com-amazonaws-schemas-schemas/src/state.rs` must stop deriving an instant from the walk position and read a seeded per-entry instant for every catalogue entry (the publication table has to cover the inventory, not a handful of rows). The handler itself (`src/ops/list_schemas.rs`) correctly copies `schema.last_modified` through.
Traces: schemas-catalog-list-schemas#task#2 (83 steps in the cluster), #task#3, #task#5, #task#6, #task#185, #task#212.

Cause 2 of 3 — SchemaSummary.VersionCount is reported as 1 for entries the catalogue publishes several versions of.
AWS: Smithy: `SchemaSummary.VersionCount` (`__long`) — "The number of versions available for the schema". The model states no value, so: recorded behavior only. The recording publishes more than one version for the `AWSAPICallviaCloudTrail` entry of many sources: `aws.a4b@AWSAPICallviaCloudTrail` = 2, `aws.acm-pca@AWSAPICallviaCloudTrail` = 2, `aws.amplify@AWSAPICallviaCloudTrail` = 2, `aws.aoss@AWSAPICallviaCloudTrail` = 2, `aws.appflow@AWSAPICallviaCloudTrail` = 3, `aws.ssm-contacts@AWSAPICallviaCloudTrail` = 2, `aws.tagging@AWSAPICallviaCloudTrail` = 2, `aws.waf-regional@AWSAPICallviaCloudTrail` = 2.
Emulator: each of those reports `VersionCount: 1`. (The hand-seeded `aws.acm@*` and `aws.a4b@RoomStateChange` counts do match, so the table exists but covers only a few rows.)
Why: `VersionCount` is how a client discovers which `SchemaVersion` values it may pin, and the count drives the versions the store actually materialises — so a client that enumerates or pins version 2 of such a schema is told it does not exist, and `DescribeSchema`/`GetCodeBindingSource` for that version fail against the emulator while they succeed against AWS.
Fix: the catalogue seed's version-count table that `managed_version_count` reads (`services/service-com-amazonaws-schemas-schemas/src/state.rs`, consumed at `ManagedEventType::schema()` and by `aws_managed_registries()` when it materialises the version map) must carry the published count for every entry that has more than one, rather than defaulting the family to one.
Traces: schemas-catalog-list-schemas#task#1, #task#21, #task#201, #task#212.

Cause 3 of 3 — the catalogue inventory omits whole event sources, so paged listings serve the wrong entries from that point on.
AWS: recorded behavior only — the published `aws.events` registry contains an entry block per event source, each source's `<source>@<EventName>` block served in name order and paged over by `Limit`/`NextToken`. The recording contains the blocks for `aws.account-resolution-center@*` (AWSAPICallviaCloudTrail, AWSConsoleActionviaCloudTrail, AWSConsoleSignInviaCloudTrail, AWSInsightviaCloudTrail, AWSMcpEventviaCloudTrail, AWSNetworkActivityEventviaCloudTrail, AWSServiceEventviaCloudTrail, …) and `aws.waf-regional@*`.
Emulator: those sources are absent from the seeded inventory, so the page that should hold them holds the following source's block instead — the page recorded for `aws.account-resolution-center@*` came back as `aws.account@*`, and the page recorded for `aws.waf-regional@*` came back as `aws.waf@*`. Because the listing is a single ordered walk, one missing source shifts the contents of that page and of every later page, which is why whole-page clusters mismatch on every index (`$.Schemas[0]`…`$.Schemas[71]`) even where the per-entry values would otherwise agree.
Why: a client paging the AWS-managed registry never sees the omitted sources at all, and `DescribeSchema`/`ExportSchema`/`PutCodeBinding` for any schema of those sources answers NotFound where AWS answers 200. It also makes every `NextToken` page boundary disagree with AWS, so a client that stored a page offset resumes at different content.
Fix: the catalogue inventory the seed is built from — the event-source list and the service-specific event-type table that `aws_managed_event_types()` concatenates in `services/service-com-amazonaws-schemas-schemas/src/state.rs` (`AWS_EVENT_SOURCES` / `LEGACY_API_CALL_SOURCES` / `AWS_SERVICE_EVENT_TYPES`) — must contain every source the published registry carries.
Traces: schemas-catalog-list-schemas#task#4, #task#215.

Not covered by any open issue: `20261118T060835Z-schemas-response-payload-framing-still-diverges-from-aws.md` is about GetCodeBindingSource/TagResource framing and `20261122T071708Z-schemas-aws-managed-cloudtrail-document-still-diverges-on.md` is about the CloudTrail document `Content` on DescribeSchema/ExportSchema; neither names ListSchemas or the catalogue's summary values, and the replay reports no owner for these 61 clusters.

## Evidence
Replay summary: trace_set simparity-wire-aws-v1, emulator_up true, steps_total 298, steps_passed 79, steps_mismatched 219, score_pct 26.5, divergence_count 64. 61 of the 64 clusters are service=schemas | ListSchemas | status=200->200 on fixture schemas-catalog-list-schemas (the other 3 are owned by existing issues and are skipped).

Cause 1 (LastModified) — schemas-catalog-list-schemas#task#2, 83 steps affected:
  $.Schemas[0]: expected {'SchemaName': 'aws.abuse@AWSAPICallviaCloudTrail', 'LastModified': '2026-07-08T18:12:15Z', 'VersionCount': 1}, got {'SchemaName': 'aws.abuse@AWSAPICallviaCloudTrail', 'LastModified': '2019-12-01T01:00:07Z', 'VersionCount': 1}
  $.Schemas[1]: expected 'LastModified': '2026-07-08T18:07:18Z', got '2019-12-01T01:00:08Z'
  $.Schemas[2]: expected '2026-07-08T18:06:55Z', got '2019-12-01T01:00:09Z'
  $.Schemas[3]: expected '2026-07-08T18:06:44Z', got '2019-12-01T01:00:10Z'
  $.Schemas[4]: expected '2026-11-04T16:24:35Z', got '2019-12-01T01:00:11Z'
  (the 'got' values advance by exactly 1s per entry from 2019-12-01T01:00:00Z)
  Same shape at #task#185 (aws.securityagent@*: expected 2026-07-08T18:12:03Z, got 2019-12-01T01:27:25Z, 59 indexes), #task#197 (aws.social-messaging@*), #task#202 (aws.ssm@*: expected 2026-07-08T18:11:29Z, got 2019-12-01T01:29:03Z).

Cause 2 (VersionCount) — schemas-catalog-list-schemas#task#1:
  $.Schemas[0]: expected {'SchemaName': 'aws.a4b@AWSAPICallviaCloudTrail', 'VersionCount': 2}, got {'SchemaName': 'aws.a4b@AWSAPICallviaCloudTrail', 'VersionCount': 1}
  #task#21: expected {'SchemaName': 'aws.appflow@AWSAPICallviaCloudTrail', 'VersionCount': 3}, got 'VersionCount': 1
  #task#5:  expected {'SchemaName': 'aws.acm-pca@AWSAPICallviaCloudTrail', 'VersionCount': 2}, got 1
  #task#201: expected {'SchemaName': 'aws.ssm-contacts@AWSAPICallviaCloudTrail', 'VersionCount': 2}, got 1
  #task#212: expected {'SchemaName': 'aws.tagging@AWSAPICallviaCloudTrail', 'VersionCount': 2}, got 1

Cause 3 (missing sources / page contents) — schemas-catalog-list-schemas#task#4 (10 steps affected):
  $.Schemas[0]: expected {'SchemaName': 'aws.account-resolution-center@AWSAPICallviaCloudTrail', 'LastModified': '2026-12-05T12:32:51Z'}, got {'SchemaName': 'aws.account@AWSAPICallviaCloudTrail', 'LastModified': '2019-12-01T01:00:21Z'}
  $.Schemas[1..6]: expected aws.account-resolution-center@{AWSConsoleActionviaCloudTrail, AWSConsoleSignInviaCloudTrail, AWSInsightviaCloudTrail, AWSMcpEventviaCloudTrail, AWSNetworkActivityEventviaCloudTrail, AWSServiceEventviaCloudTrail}, got the corresponding aws.account@* entries
  #task#215: $.Schemas[0..6]: expected aws.waf-regional@{AWSAPICallviaCloudTrail (VersionCount 2), AWSConsoleActionviaCloudTrail, AWSConsoleSignInviaCloudTrail, AWSInsightviaCloudTrail, AWSMcpEventviaCloudTrail, AWSNetworkActivityEventviaCloudTrail, AWSServiceEventviaCloudTrail}, got the aws.waf@* entries (72 indexes mismatched on that page)

Source grounding: services/service-com-amazonaws-schemas-schemas/src/state.rs — CATALOGUE_PUBLICATION_INSTANT = "2019-12-01T01:00:00Z" (line 2509), CATALOGUE_PASS_INTERVAL = 1s (line 2521), CataloguePass::published_at() (lines 2264-2276), managed_last_modified() fallback (lines 2224-2229), aws_managed_event_types() inventory assembly (lines 2645-2664), aws_managed_registries() version materialisation (lines 2728-2774). Handler: src/ops/list_schemas.rs lines 240-262 copies last_modified / versions.len() straight through, so the defect is in the seed, not the handler. Model: smithy_query(query="shape", shape="SchemaSummary") — LastModified (__timestampIso8601, date-time) "The date and time that schema was modified"; VersionCount (__long) "The number of versions available for the schema".

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture `schemas-catalog-list-schemas` (trace set simparity-wire-aws-v1), or by hand:
   a. Cause 1: ListSchemas with RegistryName=aws.events and a NextToken paging to the `aws.abuse` block (replay step task#2). Compare each SchemaSummary.LastModified against the recording: the emulator returns 2019-12-01T01:00:07Z, 01:00:08Z, 01:00:09Z … a 1s ramp, where AWS returns the per-entry publication instants (2026-07-08T18:12:15Z, 18:07:18Z, 18:06:55Z …).
   b. Cause 2: ListSchemas paging to the `aws.a4b` block (task#1) or the `aws.appflow` block (task#21) and read VersionCount for `<source>@AWSAPICallviaCloudTrail`: 1 from the emulator, 2 and 3 respectively in the recording.
   c. Cause 3: ListSchemas with SchemaNamePrefix="aws.account-resolution-center@" (or page to task#4), and with SchemaNamePrefix="aws.waf-regional@" (or page to task#215): the emulator returns an empty/next-source page, the recording returns that source's seven CloudTrail-family entries.
3. Re-replay the fixture after the fix; all 61 ListSchemas clusters must pass, not only the paged step named in Issue-Step.
