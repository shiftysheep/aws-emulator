Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-get-package-version-history
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-get-package-version-history opensearch-catalog-describe-packages
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|status
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: opensearch|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 60c8cd6642045e0f9f2d2a651f7f26dd5df60daa

# opensearch package catalog: GetPackageVersionHistory refuses published PackageIDs with 400 and per-version plugin metadata is emulator-generated

> _Note: this issue was identified against the code base at commit `60c8cd6642045e0f9f2d2a651f7f26dd5df60daa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionHistory

## Description
Six wire clusters show that the opensearch package catalog the emulator serves is generated rather than the published catalog: most published PackageIDs have no history at all (HTTP 400 instead of 200), and for the ones that do resolve, the per-version plugin metadata and configuration flags are synthesized. Six distinct replay clusters, all with owned_by empty and stub_path empty.

Cause 1 of 6 (representative, HIGH): GetPackageVersionHistory answers HTTP 400 for published PackageIDs instead of 200 with the version history. This single cluster covers 90 replayed steps (task#8 through task#32 of the fixture and its cluster members).
AWS: Smithy: GetPackageVersionHistory is GET /2021-01-01/packages/{PackageID}/history, PackageID @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$ bound as an httpLabel; on success it answers 200 with PackageID echoed and PackageVersionHistoryList (list of PackageVersionHistory{PackageVersion, CommitMessage, CreatedAt, PluginProperties, PackageConfiguration}). A well-formed PackageID that the account's catalog does not contain is ResourceNotFoundException (modelled httpError 409); a 400 BaseException/ValidationException is for a malformed request, not for a catalogued package. The recorded response for these steps is 200 with the echoed PackageID and a populated PackageVersionHistoryList.
Emulator: answers HTTP 400 and the response carries no PackageID and no PackageVersionHistoryList at all (both reported missing, actual None), for PackageIDs that match the modelled pattern and are published by the catalog (e.g. a pkg-<hex> id whose recorded history has two versions v1/v2 of a ZIP-PLUGIN package). The refusal's error code and message are not asserted by these steps, so only the status is quoted here: expected 200, got 400.
Why: every published package in the catalog is unreadable. A client listing packages and then walking each package's version history - the documented way to pick a version to associate with a domain - gets a hard client error on a request AWS serves, so the whole package-association flow is unreachable, and the 400 also mis-classifies the condition: it tells the client its request was bad rather than that the resource was not found.
Fix: the GetPackageVersionHistory handler and the package catalog state it reads - every PackageID the catalog publishes must resolve to its history, and a genuinely unknown well-formed id must be ResourceNotFoundException rather than 400.
Traces: opensearch-catalog-get-package-version-history#task#8 (200 -> 400, $.PackageID, $.PackageVersionHistoryList, status; 90 affected steps, cluster members task#8..task#32).

Cause 2 of 6: DescribePackages serves generated rows instead of the published package catalog.
AWS: Smithy: DescribePackages is POST /2021-01-01/packages/describe returning PackageDetailsList; each PackageDetails carries AvailablePluginProperties -> PluginProperties{Name, Description, Version, ClassName, UncompressedSizeInBytes} and AvailablePackageConfiguration. The catalog is published data: for a given PackageID/PackageName at a given AvailablePackageVersion, the plugin Version string and UncompressedSizeInBytes are fixed facts of that release, not per-run values.
Emulator: nearly every element of PackageDetailsList diverges from the recorded catalog (the cluster reports ~96 list indices). For the ZIP-PLUGIN package titaniam-lockbox at AvailablePackageVersion 'v2' the emulator reports AvailablePluginProperties.Version '1.7.3_33' and UncompressedSizeInBytes 9938215 where the catalog publishes Version '1.7.3_40' and UncompressedSizeInBytes 9857278; PackageID, PackageName, PackageStatus, CreatedAt, LastUpdatedAt and the configuration block match, so the rows are the right packages with synthesized release metadata.
Why: a client that selects a plugin build by version string or sizes its storage from UncompressedSizeInBytes is given values AWS never published for that package version.
Fix: the package catalog state/seed that DescribePackages projects - the per-version plugin properties must come from the published catalog, not be generated per package.
Traces: opensearch-catalog-describe-packages#task#1 (DescribePackages, 200 -> 200, $.PackageDetailsList[*]).

Cause 3 of 6: GetPackageVersionHistory reports RequiresRestartForConfigurationUpdate true where the catalog publishes false, and synthesizes plugin sizes.
AWS: PackageVersionHistory.PackageConfiguration carries the configuration details for that SPECIFIC version; the recorded history for titaniam-lockbox has RequiresRestartForConfigurationUpdate false on the older versions, with the per-version PluginProperties fixed by the release.
Emulator: reports RequiresRestartForConfigurationUpdate true on those versions, and for v2 reports UncompressedSizeInBytes 9655301 where the catalog publishes 9786092.
Why: the restart flag is what tells a client whether applying a configuration update to a domain forces a restart; flipping it to true for every version makes the emulator claim a disruptive change AWS does not require, and the sizes are wrong for the same versions.
Fix: per-version PackageConfiguration and PluginProperties in the package catalog state, read by the GetPackageVersionHistory handler - the configuration must be stored per version rather than defaulted.
Traces: opensearch-catalog-get-package-version-history#task#3 (200 -> 200, $.PackageVersionHistoryList[1], [2], [3]).

Cause 4 of 6: the same per-version divergence on a longer history page.
AWS: as Cause 3 - each PackageVersionHistory entry carries that version's own PackageConfiguration and PluginProperties; the recording has RequiresRestartForConfigurationUpdate false on the affected versions.
Emulator: reports RequiresRestartForConfigurationUpdate true on entries [2], [4] and [5] of the history while the remaining fields (PackageVersion, CreatedAt, CommitMessage, ClassName, Name, Description) match.
Why: same as Cause 3, on a different package/version page - so a fix that special-cases one page does not close it.
Fix: same component as Cause 3 (per-version configuration in package catalog state).
Traces: opensearch-catalog-get-package-version-history#task#4 (200 -> 200, $.PackageVersionHistoryList[2], [4], [5]).

Cause 5 of 6: the newest versions of a package carry the wrong plugin Version string and size.
AWS: for a package's newest versions the catalog publishes exact PluginProperties - e.g. titaniam-lockbox v2 -> Version '1.7.3_40', UncompressedSizeInBytes 9857278; v1 -> Version '1.7.1_38', UncompressedSizeInBytes 9857129.
Emulator: answers Version '1.7.3_33' / 9938215 for v2 and Version '1.7.2_31' / 9912470 for v1 - the PackageVersion labels and CreatedAt timestamps match, only the release metadata is synthesized.
Why: a client pinning a plugin build by its version string resolves to a build that does not exist.
Fix: package catalog state - the same generated plugin metadata as Cause 2, reached through the history read.
Traces: opensearch-catalog-get-package-version-history#task#5 (200 -> 200, $.PackageVersionHistoryList[0], [1]; cluster also covers #task#7).

Cause 6 of 6: a second package's history shows the same generated metadata, so the defect is not package-specific.
AWS: for babel-street-match v3 the catalog publishes PluginProperties.Version '2.15.0.1' and UncompressedSizeInBytes 8096297134, with PackageConfiguration.ConfigurationRequirement OPTIONAL and the published LicenseFilepath.
Emulator: answers Version '2.15.0.3' and UncompressedSizeInBytes 8041662930 for the same version, with the rest of the entry matching.
Why: confirms the synthesized release metadata is catalog-wide, so the fix must replace the generator for all packages, not patch one entry.
Fix: package catalog state (same component), verified across more than one package.
Traces: opensearch-catalog-get-package-version-history#task#6 (200 -> 200, $.PackageVersionHistoryList[0], [1], [2]).

Related but non-covering: 20261227T085101Z-opensearch-package-catalog-reads-serve-emulator-authored-metadata.md is RESOLVED (a resolved issue never covers a failure - this is its regression), and the open issue 20261228T172127Z-opensearch-published-catalog-reads-serve-emulator-generated-rows.md covers instance types and reserved-instance offerings, not packages. The replay reports owned_by empty for all six clusters here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up true, bootstrap_signal false, 811 steps, 689 passed, 121 mismatched).

1) opensearch-catalog-get-package-version-history#task#8 - GetPackageVersionHistory, expected 200, actual 400, affected_count 90 (cluster members task#8 .. task#32):
   status: expected 200, got 400
   $.PackageID: missing (expected 'pkg-e4fafb0221d147cb0fe84ab6882bf6c296d61930', got None)
   $.PackageVersionHistoryList: missing (expected a 2-entry v2/v1 history for the titaniam-lockbox ZIP-PLUGIN, got None)

2) opensearch-catalog-describe-packages#task#1 - DescribePackages, expected 200, actual 200, ~96 diverging PackageDetailsList indices. Example (index 4, titaniam-lockbox v2):
   expected AvailablePluginProperties {'Version': '1.7.3_40', 'UncompressedSizeInBytes': 9857278, ...}
   got      AvailablePluginProperties {'Version': '1.7.3_33', 'UncompressedSizeInBytes': 9938215, ...}

3) opensearch-catalog-get-package-version-history#task#3 - expected 200, actual 200, $.PackageVersionHistoryList[1],[2],[3]:
   expected PackageConfiguration.RequiresRestartForConfigurationUpdate False, got True
   v2 expected PluginProperties.UncompressedSizeInBytes 9786092, got 9655301

4) opensearch-catalog-get-package-version-history#task#4 - expected 200, actual 200, $.PackageVersionHistoryList[2],[4],[5]:
   expected PackageConfiguration.RequiresRestartForConfigurationUpdate False, got True

5) opensearch-catalog-get-package-version-history#task#5 (cluster also covers #task#7) - expected 200, actual 200, $.PackageVersionHistoryList[0],[1]:
   v2 expected PluginProperties {'Version': '1.7.3_40', 'UncompressedSizeInBytes': 9857278}, got {'Version': '1.7.3_33', 'UncompressedSizeInBytes': 9938215}
   v1 expected PluginProperties {'Version': '1.7.1_38', 'UncompressedSizeInBytes': 9857129}, got {'Version': '1.7.2_31', 'UncompressedSizeInBytes': 9912470}

6) opensearch-catalog-get-package-version-history#task#6 - expected 200, actual 200, $.PackageVersionHistoryList[0],[1],[2]:
   babel-street-match v3 expected PluginProperties {'Version': '2.15.0.1', 'UncompressedSizeInBytes': 8096297134}, got {'Version': '2.15.0.3', 'UncompressedSizeInBytes': 8041662930}

Model grounding (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json): GetPackageVersionHistory GET /2021-01-01/packages/{PackageID}/history, PackageID httpLabel required @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$, output {PackageID, PackageVersionHistoryList, NextToken}, errors AccessDeniedException(403), BaseException(400, defaulted), InternalException(500), ResourceNotFoundException(409), ValidationException(400); PackageVersionHistory {PackageVersion, CommitMessage @length 0..160, CreatedAt timestamp, PluginProperties, PackageConfiguration}; PluginProperties {Name, Description, Version, ClassName, UncompressedSizeInBytes long}; DescribePackages POST /2021-01-01/packages/describe -> PackageDetailsList.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture opensearch-catalog-get-package-version-history, step task#8 (and its cluster members task#9..task#32) - GET /2021-01-01/packages/{PackageID}/history for a published pkg-<hex> PackageID: the emulator answers HTTP 400 with no PackageID and no PackageVersionHistoryList, where the recording answers 200 with both.
4. Cause 2: replay fixture opensearch-catalog-describe-packages, step task#1 - POST /2021-01-01/packages/describe and compare PackageDetailsList[*].AvailablePluginProperties.Version / .UncompressedSizeInBytes against the recorded catalog.
5. Causes 3-6: replay fixture opensearch-catalog-get-package-version-history, steps task#3, task#4, task#5 (and task#7) and task#6 - read PackageVersionHistoryList[*].PackageConfiguration.RequiresRestartForConfigurationUpdate and PluginProperties.Version / .UncompressedSizeInBytes: the emulator reports the restart flag true where the recording has false, and synthesized plugin version strings and sizes.
