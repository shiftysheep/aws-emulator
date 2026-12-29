Issue-Source: trace-sweep-divergence
Issue-Trace: emr-describe-release-label-max-results-range
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-describe-release-label-max-results-range
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.Applications[*].Version
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 881bbe7136c554917b305d4ccc17722eb405c5f1

# EMR DescribeReleaseLabel serves stale Applications versions for a release label

> _Note: this issue was identified against the code base at commit `881bbe7136c554917b305d4ccc17722eb405c5f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReleaseLabel

## Description
One NET-NEW root cause in the EMR crate (service token `elasticmapreduce`), found by replaying wire corpus simparity-wire-aws-v1 against the booted emulator.

Cause 1 of 1: DescribeReleaseLabel projects a stale application catalog — the `Applications` list it returns for a release label carries older component versions than the ones that EMR release actually ships. Fixture emr-describe-release-label-max-results-range, step task#1 (cluster also covers task#2, task#3, task#4 of the same fixture, i.e. every MaxResults value in the range sweep).

AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeReleaseLabel(ReleaseLabel: String, NextToken: String, MaxResults: MaxResultsNumber @range 1..100) -> output {ReleaseLabel: String, Applications: SimplifiedApplicationList, NextToken: String, AvailableOSReleases: OSReleaseList}; errors InvalidRequestException (400), InternalServerException (500). The catalog CONTENT is recorded behavior only: the model does not enumerate versions. The recording shows that for the requested release label AWS returns, for each bundled application, the `Name` plus the `Version` that release of EMR actually bundles, and that the same list is returned (paged) regardless of the MaxResults value used to page it. The requirement is therefore that the version reported for each application is the version the requested EMR release ships, not a version from an earlier release; the individual version strings below are this recording's snapshot of that catalog and are not themselves the requirement.

Emulator: HTTP 200 with the right shape and the right application names and ordering, but a whole generation of versions behind for many entries: 9 of the list's entries report an older `Version` than the recorded one at the same index — `$.Applications[1].Version` '1.19.0' instead of '1.20.0', `[2]` '2.5.8' instead of '2.6.2', `[9]` '0.7.1' instead of '0.8.0', `[11]` '5.1.3' instead of '5.2.1', `[13]` '0.284' instead of '0.287', `[14]` '3.5.5' instead of '3.5.6', `[15]` '2.11.0' instead of '2.19.0', `[17]` '435' instead of '476', `[19]` '3.9.1' instead of '3.9.3'. The same stale values come back for every MaxResults in the sweep (task#1..task#4), so this is the seed/projection, not a paging artifact.

Why: DescribeReleaseLabel is how a client discovers which application versions a given EMR release provides, so that it can pin a job's runtime (Spark/Trino/Presto/Flink/HBase and friends) or gate a feature on a minimum version. A client reading the emulator's catalog concludes the release bundles an older component than it does: a minimum-version gate that should pass fails against the emulator (or passes against the emulator and then selects a configuration real EMR rejects), and configuration templates generated from the advertised versions name artifacts that do not exist for that release. Nothing errors — the wrong answer is served with a 200 — so the divergence surfaces only as a wrong runtime choice downstream.

Fix: the EMR crate's release-label catalog seed data and the DescribeReleaseLabel handler that projects `Applications` from it — the per-release application-version table must be the versions the requested release label ships, and the projection must be independent of MaxResults.

Traces: emr-describe-release-label-max-results-range#task#1 (cluster also covers #task#2, #task#3, #task#4).

Related open issues that do NOT cover this: 20261218T135838Z-elasticmapreduce-emr-describereleaselabel-os-release-catalog-identifier-echo-in.md covers the `AvailableOSReleases` catalog on a DIFFERENT fixture/step (elasticmapreduce-release-label-and-instance-type-catalog#task#2) and carries no replay key for any step of emr-describe-release-label-max-results-range; the replay reports this cluster with an empty `owned_by` and an empty `stub_path`.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, steps_total 856, steps_passed 827, steps_mismatched 26, steps_errored 3, score_pct 96.6, divergence_count 16).

Cluster: fixture emr-describe-release-label-max-results-range, step task#1, operation DescribeReleaseLabel, service elasticmapreduce, verdict mismatch, expected_status 200, actual_status 200, stub_path "" and owned_by [] (net-new), affected_count 4 (emr-describe-release-label-max-results-range#task#1, #task#2, #task#3, #task#4).

divergence_key: service=elasticmapreduce|DescribeReleaseLabel|status=200->200|keys=$.Applications[11].Version,$.Applications[13].Version,$.Applications[14].Version,$.Applications[15].Version,$.Applications[17].Version,$.Applications[19].Version,$.Applications[1].Version,$.Applications[2].Version,$.Applications[9].Version

detail (expected = AWS recording, got = emulator):
  $.Applications[1].Version:  expected '1.20.0', got '1.19.0'
  $.Applications[2].Version:  expected '2.6.2',  got '2.5.8'
  $.Applications[9].Version:  expected '0.8.0',  got '0.7.1'
  $.Applications[11].Version: expected '5.2.1',  got '5.1.3'
  $.Applications[13].Version: expected '0.287',  got '0.284'
  $.Applications[14].Version: expected '3.5.6',  got '3.5.5'
  $.Applications[15].Version: expected '2.19.0', got '2.11.0'
  $.Applications[17].Version: expected '476',    got '435'
  $.Applications[19].Version: expected '3.9.3',  got '3.9.1'

Status (200) and the list's names/ordering agree; only the version values diverge, identically across all four MaxResults values in the sweep. Those literal version strings are the recording's catalog snapshot — the requirement is that each application's reported version is the one the requested release label bundles.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`).
2. Replay emr-describe-release-label-max-results-range#task#1 — DescribeReleaseLabel for the fixture's ReleaseLabel with the fixture's MaxResults.
3. Compare the response's `Applications` list against the recorded one entry by entry: assert HTTP 200 and that each entry's `Name` AND `Version` match the recorded catalog for that release label (the recording's indices 1, 2, 9, 11, 13, 14, 15, 17 and 19 are the ones that currently report an older version).
4. Replay #task#2, #task#3 and #task#4 of the same fixture (the other MaxResults values) and assert the same `Applications` versions come back for each, i.e. the catalog is MaxResults-independent.
5. All four steps must pass before this issue is closed.

## Resolution

Cause 1 FIXED. The release catalog's application table in
`services/service-com-amazonaws-emr-elasticmapreduce/src/state/release_catalog.rs`
(`APPLICATION_CATALOG`) held no row for nine applications on the release line the request
names, so `CatalogApplication::version_at` resolved each of them to the newest row AT OR
BELOW that line — a row published several lines (for some of them a whole series) earlier —
and the release advertised the component versions an older release bundles. The table now
carries a row for the line that bumps each of Flink, HBase, Livy, Phoenix, Presto, Spark,
TensorFlow, Trino and ZooKeeper, so every release from that line on reports the version it
ships. The projection was already right and is unchanged: `DescribeReleaseLabel` reports the
whole entry whatever the reserved `MaxResults` carries, which is why the same versions came
back for every value of the sweep.

Covered by test
`services/service-com-amazonaws-emr-elasticmapreduce/tests/all/release_line_application_version_bumps.rs`:
a table over thirteen version boundaries spanning the 5.x, 6.x and 7.x series asserts that the
line that bumps an application reports the bumped version, the line below it its own, and a
later release the bumped one until the next bump; a second test reads the same versions back
off a launched cluster's `Applications` (one catalog, two readers); a third asserts the
published versions do not depend on the reserved page size.
