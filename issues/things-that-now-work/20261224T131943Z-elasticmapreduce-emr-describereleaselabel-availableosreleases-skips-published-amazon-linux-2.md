Issue-Source: trace-sweep-divergence
Issue-Trace: elasticmapreduce-release-label-and-instance-type-catalog
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticmapreduce-release-label-and-instance-type-catalog
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.AvailableOSReleases[*]
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: f261d1455273d90c67d67c4e21ad2770cfbe7294

# EMR DescribeReleaseLabel AvailableOSReleases skips published Amazon Linux 2 releases

> _Note: this issue was identified against the code base at commit `f261d1455273d90c67d67c4e21ad2770cfbe7294`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReleaseLabel

## Description
One NET-NEW root cause in the EMR crate (service token `elasticmapreduce`), found by replaying wire corpus simparity-wire-aws-v1 against the booted emulator. The replay reports this cluster with an EMPTY `stub_path` and an EMPTY `owned_by`, i.e. no open issue carries its replay key.

Cause 1 of 1: DescribeReleaseLabel's `AvailableOSReleases` catalog omits Amazon Linux 2 releases the generation published, so every slot below the omission names an older release than the one AWS reports there. Fixture elasticmapreduce-release-label-and-instance-type-catalog, step task#2.

AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeReleaseLabel(ReleaseLabel: String, NextToken: String, MaxResults: MaxResultsNumber @range 1..100) -> output {ReleaseLabel: String, Applications: SimplifiedApplicationList, NextToken: String, AvailableOSReleases: OSReleaseList of OSRelease{Label: String}}; errors InvalidRequestException (client, httpError 400) and InternalServerException (server, httpError 500). OSRelease$Label is documented as "The Amazon Linux release specified for a cluster in the RunJobFlow request", in the dotted release-note form. The catalog CONTENT is recorded behavior only - the model does not enumerate it. The recording shows AWS answering HTTP 200 with the Amazon Linux releases available to the requested EMR release, newest build first, as a DENSE descending list: every release that generation published in the covered stretch occupies the one slot its own build date gives it, including its patch suffix (`.0`, `.1`, `.4`). The requirement is therefore positional completeness of the published series, not any one label: the Nth entry must be the Nth-newest Amazon Linux release offered for that EMR release. The individual label strings quoted under Evidence are this recording's snapshot of that series and are not themselves the requirement.

Emulator: HTTP 200, right shape and right ordering rule, but the served list is SHORT in the 2024-2025 stretch: 15 indices from `$.AvailableOSReleases[16]` down to `[39]` report a release built earlier than the recorded one at the same index (e.g. index 16 reports a release from 2025-04 where the recording has one from 2025-06, index 25 one from 2024-08 where the recording has one from 2025-01, index 39 one from 2023-12 where the recording has one from 2024-05). The verdict reads as 'missing' per index because each slot holds a label from further down the series: the shift is cumulative, which is the signature of absent entries rather than mis-sorted ones. Two of the absent entries differ from a held label only in the patch suffix, so the generation's re-published build is reported as its earlier `.0` build.

Why: `AvailableOSReleases` is how a client discovers which `OsReleaseLabel` it may pass to RunJobFlow for a given release label. A client that reads the head of the list to pin "the current Amazon Linux release", or walks N entries back to pin a known-good older one, resolves a different AMI/OS generation against the emulator than against AWS: the label it picks is older than the one real EMR offers at that position, and a label real EMR does offer is reported as not existing. Nothing errors - the wrong catalog is served with a 200 - so the divergence only surfaces later as the wrong OS generation being launched or a pinning assertion failing.

Fix: the EMR crate's Amazon Linux release-catalog seed data and the DescribeReleaseLabel handler that projects `AvailableOSReleases` from it. The per-generation table must carry every release-note label the generation published across the stretch the answer covers, each with the patch suffix the notes give it; the handler already derives the order from the encoded build, so a complete table is what makes the Nth slot the Nth-newest offered release.

Traces: elasticmapreduce-release-label-and-instance-type-catalog#task#2 (affected_count 1). Code citations for the fixer: services/service-com-amazonaws-emr-elasticmapreduce/src/state/release_catalog.rs lines 666-750 (`AMAZON_LINUX_2_OS_RELEASES`, whose own comment at lines 681-686 records that the generation published further releases between the entries it holds) and the `os_releases_for` projection it names.

Related issues that do NOT cover this: 20261218T135838Z-elasticmapreduce-emr-describereleaselabel-os-release-catalog-identifier-echo-in.md names the SAME fixture/step for an earlier state of this catalog, but it is RESOLVED - its own Resolution section states that the replayed step still diverges and that the remaining slots are labels the emulator holds no entry for, so it no longer owns this key and a resolved issue never covers a failure. 20261222T032539Z-elasticmapreduce-emr-describereleaselabel-serves-stale-applications-versions-for-a.md is a DIFFERENT output member (`Applications[*].Version`) on a different fixture (emr-describe-release-label-max-results-range) and carries no replay key for this step.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, steps_total 856, steps_passed 830, steps_mismatched 26, steps_errored 0, steps_blocked 0, score_pct 97.0, divergence_count 15).

Cluster: fixture elasticmapreduce-release-label-and-instance-type-catalog, step task#2, operation DescribeReleaseLabel, service elasticmapreduce, verdict mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path "" and owned_by [] (net-new).

divergence_key: service=elasticmapreduce|DescribeReleaseLabel|status=200->200|keys=$.AvailableOSReleases[16],$.AvailableOSReleases[17],$.AvailableOSReleases[18],$.AvailableOSReleases[21],$.AvailableOSReleases[22],$.AvailableOSReleases[23],$.AvailableOSReleases[24],$.AvailableOSReleases[25],$.AvailableOSReleases[28],$.AvailableOSReleases[30],$.AvailableOSReleases[33],$.AvailableOSReleases[34],$.AvailableOSReleases[35],$.AvailableOSReleases[37],$.AvailableOSReleases[39]

detail (expected = AWS recording, got = emulator), each reported as 'missing' because the slot holds a label from further down the series:
  [16]: expected {'Label': '2.0.20250610.0'}, got {'Label': '2.0.20250428.0'}
  [17]: expected {'Label': '2.0.20250527.1'}, got {'Label': '2.0.20250414.0'}
  [18]: expected {'Label': '2.0.20250512.0'}, got {'Label': '2.0.20250116.0'}
  [21]: expected {'Label': '2.0.20250321.0'}, got {'Label': '2.0.20241031.0'}
  [22]: expected {'Label': '2.0.20250305.0'}, got {'Label': '2.0.20241011.0'}
  [23]: expected {'Label': '2.0.20250220.0'}, got {'Label': '2.0.20241001.0'}
  [24]: expected {'Label': '2.0.20250201.0'}, got {'Label': '2.0.20240910.0'}
  [25]: expected {'Label': '2.0.20250123.4'}, got {'Label': '2.0.20240816.0'}
  [28]: expected {'Label': '2.0.20241113.1'}, got {'Label': '2.0.20240620.0'}
  [30]: expected {'Label': '2.0.20241014.0'}, got {'Label': '2.0.20240503.0'}
  [33]: expected {'Label': '2.0.20240809.0'}, got {'Label': '2.0.20240306.2'}
  [34]: expected {'Label': '2.0.20240719.0'}, got {'Label': '2.0.20240223.0'}
  [35]: expected {'Label': '2.0.20240709.1'}, got {'Label': '2.0.20240206.1'}
  [37]: expected {'Label': '2.0.20240610.1'}, got {'Label': '2.0.20240124.0'}
  [39]: expected {'Label': '2.0.20240521.0'}, got {'Label': '2.0.20231218.0'}

Status (200), response shape and the newest-first ordering rule all agree; only the membership of the series diverges, and the displacement grows with depth (one generation behind at index 16, roughly five months behind at index 39), which is what absent entries produce rather than a sort defect. Note indices 28 and 35: the expected labels '2.0.20241113.1' and '2.0.20240709.1' differ from labels the emulator does hold ('2.0.20241113.0', '2.0.20240709.0') only in the patch suffix, so the re-published build is absent as well. These literal labels are the recording's snapshot of the published series; the requirement is that slot N holds the Nth-newest Amazon Linux release offered for the requested EMR release.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`).
2. Replay elasticmapreduce-release-label-and-instance-type-catalog#task#2 - DescribeReleaseLabel for the fixture's ReleaseLabel.
3. Assert HTTP 200 and compare `AvailableOSReleases` against the recorded catalog entry by entry: each index must carry the same `Label` as the recording, including its patch suffix. Indices 16, 17, 18, 21, 22, 23, 24, 25, 28, 30, 33, 34, 35, 37 and 39 are the ones that currently report an older release than the recording.
4. Confirm the list is dense and newest-build-first with no stretch of the generation skipped: walking from the head, no slot may hold a release older than the next release the generation published after the one in the slot above it.
5. The step must pass before this issue is closed.

## Resolution

Cause 1 FIXED. The Amazon Linux 2 seed table in
`services/service-com-amazonaws-emr-elasticmapreduce/src/state/release_catalog.rs`
(`AMAZON_LINUX_2_OS_RELEASES`) held only some of the releases the generation published
between 2024 and 2025, so the slot each absent release owned — and every slot below it —
carried a release built earlier than the one offered there. The table now carries every
release-note label of that stretch, each with the revision suffix the notes give it, so a
day the generation re-published is two releases (`.0` and the revision that superseded it).
`os_releases_for` already derives the newest-first order from the build each label encodes,
so the handler and the projection were left unchanged.

Covered by tests
`services/service-com-amazonaws-emr-elasticmapreduce/tests/all/amazon_linux_published_series_density.rs`:
consecutively published releases are offered once each and in ADJACENT slots (a table over
both generations, several Amazon EMR release families, several stretches of each generation
and days published twice), and no two-month window of the Amazon Linux 2 history is skipped.

