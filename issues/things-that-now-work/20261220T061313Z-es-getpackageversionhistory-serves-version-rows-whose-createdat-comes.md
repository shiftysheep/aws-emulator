Issue-Source: trace-sweep-divergence
Issue-Trace: es-catalog-get-package-version-history
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-catalog-get-package-version-history
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*]
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: f9201f07f3df4aba01c58b062be52c4a80c4200d

# es GetPackageVersionHistory serves version rows whose CreatedAt comes from the package record instead of the per-version creation time

> _Note: this issue was identified against the code base at commit `f9201f07f3df4aba01c58b062be52c4a80c4200d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionHistory

## Description
ONE cause must be closed before this issue is fixed.

Cause 1 of 1: GetPackageVersionHistory answers 200 for a resolvable catalog package, but every PackageVersionHistory row it serves carries the wrong CreatedAt, and rows with no commit message omit CommitMessage entirely (fixture es-catalog-get-package-version-history, step task#3).

AWS: Smithy (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): GetPackageVersionHistory, GET /2015-01-01/packages/{PackageID}/history, required httpLabel PackageID, output PackageID + PackageVersionHistoryList (+ NextToken), paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults @range max 100}; PackageVersionHistory members PackageVersion, CommitMessage (@length 0..160, doc 'A message associated with the version.') and CreatedAt (timestamp, doc 'Timestamp which tells creation time of the package version.'). Beyond that the model does not say what the values are, so this is recorded behavior only: the recording shows one PackageVersionHistory row per existing version of the requested package, newest version first, where each row's CreatedAt is the instant THAT version was created — so the rows carry distinct, strictly decreasing timestamps that track the package's own version timeline, the newest row's CreatedAt equals the package's LastUpdatedAt as DescribePackages reports it, and the oldest row's CreatedAt equals the package's CreatedAt. Every row carries the CommitMessage member, serialized as null where that version has no commit message and as the stored text where it has one. The particular epoch values in the recording (e.g. v4 at 1746783209.179, v3 at 1744287437.187, v2 at 1733926466.924, v1 at 1730976856.148) are filler for those slots and are NOT the requirement; the requirement is the per-version timeline just described, consistent with the same package's catalog record.

Emulator: answers status 200 with the right PackageVersion sequence (v4, v3, v2, v1) but a different timeline: every row's CreatedAt is taken from the emulator's own package record rather than from the version's creation time, so the whole list is shifted off the recorded timeline (replay reports PackageVersionHistoryList[0..3] as both 'missing' and 'extra' at the same index — v4 CreatedAt 1744812906.457 instead of 1746783209.179, v3 1737544118.903 instead of 1744287437.187, v2 1716938455.271 instead of 1733926466.924, v1 1709146382.104 instead of 1730976856.148). The two endpoints of the emulator's series are exactly the CreatedAt/LastUpdatedAt pair its own DescribePackages row for this package carries (1709146382.104 / 1744812906.457, see the divergence on es-catalog-describe-packages#task#1), i.e. the handler derives the history timestamps from the package record's create/update pair instead of storing a creation time per version. In addition, the rows for versions with no commit message (v1, v3, v4) are serialized with no CommitMessage member at all, where the recording has the member present with a null value; the one row that does have a message (v2, 'Version 1.4.5 of the plugin deprecates the index.codec setting') carries it.

Why: a client that reads version history to decide whether a newer package version is available, or to correlate a version with the domain association that picked it up, gets creation instants that do not match the package it just described — the newest row disagrees with the package's LastUpdatedAt, so an 'is there anything newer than what I associated?' comparison is decided on fabricated times. A client that reads row['CommitMessage'] without a default raises a KeyError on the rows AWS serves as null, and one that distinguishes 'no message' from 'member absent' cannot.

Fix: the es package state that backs GetPackageVersionHistory — each stored package version needs its own creation timestamp recorded when the version is seeded/created, and the operation's handler must project that per-version value into each row's CreatedAt (newest first) instead of synthesizing the series from the package record's CreatedAt/LastUpdatedAt; its serializer must emit CommitMessage on every row, null when the version has none.

This cause is net-new: the replay marked it with an empty owned_by and no blocking stub. Open issue 20261213T222712Z-es-package-catalog-reads-and-package-not-found.md owns the neighbouring GetPackageVersionHistory cluster that still answers 404 (now step task#4) and the truncated DescribePackages catalog, but it does not carry this replay key and its Cause 2 is about the 404, not about the values served on a successful 200. Open issue 20261220T042237Z-opensearch-package-catalog-diverges-from-aws-describepackages-and.md covers the same shape of defect on the opensearch service, which is a different service token.

Traces: es-catalog-get-package-version-history#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 289 steps, 134 passed, 155 mismatched, score 46.4%).

es-catalog-get-package-version-history#task#3, GetPackageVersionHistory, expected status 200 / actual 200, verdict mismatch, affected_count 1:
  $.PackageVersionHistoryList[0]: missing (expected {'CommitMessage': None, 'CreatedAt': 1746783209.179, 'PackageVersion': 'v4'}, got {'PackageVersion': 'v4', 'CreatedAt': 1744812906.457})
  $.PackageVersionHistoryList[1]: missing (expected {'CommitMessage': None, 'CreatedAt': 1744287437.187, 'PackageVersion': 'v3'}, got {'PackageVersion': 'v3', 'CreatedAt': 1737544118.903})
  $.PackageVersionHistoryList[2]: missing (expected {'CommitMessage': 'Version 1.4.5 of the plugin deprecates the index.codec setting', 'CreatedAt': 1733926466.924, 'PackageVersion': 'v2'}, got {'PackageVersion': 'v2', 'CommitMessage': 'Version 1.4.5 of the plugin deprecates the index.codec setting', 'CreatedAt': 1716938455.271})
  $.PackageVersionHistoryList[3]: missing (expected {'CommitMessage': None, 'CreatedAt': 1730976856.148, 'PackageVersion': 'v1'}, got {'PackageVersion': 'v1', 'CreatedAt': 1709146382.104})
  the same four indices are reported again as 'extra' with the same pairs (the comparator matches rows by identity, so each recorded row is unmatched and each served row is unaccounted for).

Correlation showing the timestamps are derived from the package record, not per version: the emulator's own DescribePackages row for this package (divergence on es-catalog-describe-packages#task#1) reports CreatedAt 1709146382.104 and LastUpdatedAt 1744812906.457 — exactly the oldest and newest CreatedAt in the history list above.

Model evidence: GetPackageVersionHistory GET /2015-01-01/packages/{PackageID}/history, output PackageID + PackageVersionHistoryList, paginated on NextToken/MaxResults; PackageVersionHistory = {PackageVersion, CommitMessage (@length 0..160), CreatedAt (timestamp, 'creation time of the package version')}.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. GET /2015-01-01/packages/{PackageID}/history (GetPackageVersionHistory) for the multi-version catalog package read by fixture es-catalog-get-package-version-history, step task#3.
4. Observe status 200 with the correct PackageVersion sequence but CreatedAt values that do not match the recorded per-version creation times — the series instead runs between the package record's own CreatedAt and LastUpdatedAt as DescribePackages reports them — and with the CommitMessage member absent on every version that has no commit message, where the recording serves it as null.
5. Compare the same package's DescribePackages row (fixture es-catalog-describe-packages, step task#1) to confirm the history endpoints equal that record's CreatedAt/LastUpdatedAt pair.
