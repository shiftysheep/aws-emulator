Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-describe-packages
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-describe-packages opensearch-catalog-get-package-version-history
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: opensearch|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*]
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: opensearch|GetPackageVersionHistory|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 6757e5524e447e98e963fd575c31073e1b7e3fa7

# opensearch package catalog reads serve emulator-authored metadata and a published PackageID is refused 400 (3 causes)

> _Note: this issue was identified against the code base at commit `6757e5524e447e98e963fd575c31073e1b7e3fa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePackages

## Description
The `opensearch` published-package plane answers from a catalog the emulator authored itself: the per-package and per-version metadata it serves differs from the published catalog on every asserted entry, and one published PackageID is not in that catalog at all, so its version history is refused 400 instead of served 200. The three clusters are bundled as one root-cause family because they all read the same package catalog source (DescribePackages and GetPackageVersionHistory). 3 causes follow; a fixer must close all three.

Related but NOT covering issues (named for the fixer, not duplicates): `20261226T222752Z-opensearch-read-only-catalog-reads-serve-emulator-authored.md` covers the instance-type, version, compatible-version and reserved-instance catalogs - a different set of lists - and explicitly excludes the package catalog; `20261226T212828Z-opensearch-5-net-new-causes-a-created-domain.md` covers created-resource settling, not catalog content. Earlier package-catalog issues (e.g. `20261216T103004Z-opensearch-published-reference-catalogs-diverge-across-instance-types.md`) are RESOLVED and therefore cover nothing here; the replay marks all three clusters unowned.

Cause 1 of 3 - DescribePackages serves rewritten package metadata (fixture `opensearch-catalog-describe-packages`, step `task#1`).
AWS: Smithy: DescribePackages POST /2021-01-01/packages/describe, output PackageDetailsList of PackageDetails {PackageID, PackageName, PackageType, PackageDescription (@length 0-1024), PackageStatus, CreatedAt, LastUpdatedAt, AvailablePackageVersion, ErrorDetails, EngineVersion (@pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$), AvailablePluginProperties: PluginProperties {Name, Description, Version, ClassName, UncompressedSizeInBytes}, AvailablePackageConfiguration, PackageOwner, ...}. For a published package AWS serves the catalog's own values verbatim: the recording's `titaniam-lockbox` ZIP-PLUGIN entry carries PackageDescription 'Updated version 1.5.8 of Opensearch 2.15 plugin', EngineVersion 'OpenSearch_2.15', AvailablePluginProperties.Description 'Use Encrypted FS provided by titaniam' with UncompressedSizeInBytes 9797125, AvailablePackageConfiguration.LicenseFilepath 'config/license.json', and PackageOwner 'Portal26'. Recorded behavior only for the exact catalog values.
Emulator: 200, but at the same list position it serves its own prose for both PackageDescription and AvailablePluginProperties.Description (a multi-sentence marketing paragraph about searching over ciphertext), a different EngineVersion ('OpenSearch_2.13' for the entry recorded as OpenSearch_2.15), a different UncompressedSizeInBytes (282122240 vs 9797125), a different LicenseFilepath ('titaniam/lockbox/licenses/lockbox-license.xml' vs 'config/license.json'), and omits PackageOwner entirely. Roughly 96 list positions diverge in this one cluster.
Why: a client that reads the package catalog to pick a plugin gets a description, engine version, license path and plugin size that are not the published ones - it associates a package built for a different engine release, looks for a license file at a path that does not exist, sizes its warm storage from a number ~29x too large, and a client that filters or displays by PackageOwner sees nothing.
Fix: the opensearch package-catalog data the DescribePackages handler reads (entry membership and the per-entry metadata, including PackageOwner), not the serializer - the wire shape is already correct.
Traces: opensearch-catalog-describe-packages#task#1.

Cause 2 of 3 - GetPackageVersionHistory serves the same rewritten metadata per version (fixture `opensearch-catalog-get-package-version-history`, step `task#3`).
AWS: Smithy: GetPackageVersionHistory GET /2021-01-01/packages/{PackageID}/history, output {PackageID, PackageVersionHistoryList, NextToken}; each history row carries PackageVersion, CommitMessage, CreatedAt, PluginProperties and PackageConfiguration. AWS serves the published per-version values: the recording's rows carry PluginProperties.Description 'Use Encrypted FS provided by titaniam' with UncompressedSizeInBytes 9797125 (v4) / 9793794 (v3) and PackageConfiguration.LicenseFilepath 'config/license.json'.
Emulator: 200 with the same emulator-authored plugin description, UncompressedSizeInBytes 282122240 and LicenseFilepath 'titaniam/lockbox/licenses/lockbox-license.xml' on every history row (4 positions diverge); PackageVersion, CommitMessage and CreatedAt agree, which confirms the rows come from the same wrong catalog record rather than from a different ordering.
Why: a client comparing versions to decide an upgrade sees identical, wrong plugin metadata on every version, so the per-version differences AWS publishes (size and configuration changes between v3 and v4) are invisible.
Fix: same catalog source as cause 1, read by the GetPackageVersionHistory handler's per-version rows.
Traces: opensearch-catalog-get-package-version-history#task#3.

Cause 3 of 3 - a published PackageID's history is refused 400 instead of served (fixture `opensearch-catalog-get-package-version-history`, step `task#4`; the cluster covers 94 steps, task#4 through task#28 of this fixture).
AWS: Smithy: GetPackageVersionHistory GET /2021-01-01/packages/{PackageID}/history, PackageID @required @httpLabel @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; errors AccessDeniedException(403), BaseException(400, defaulted), InternalException(500), ResourceNotFoundException(409), ValidationException(400). For a published package id AWS answers 200 with PackageID echoed and the full PackageVersionHistoryList; the recording asserts PackageID 'pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1' with its v6..v1 rows. Note that even for a package that does not exist the modelled refusal is ResourceNotFoundException at HTTP 409, never 400.
Emulator: 400, with none of the output members present ($.PackageID missing, $.PackageVersionHistoryList missing). Hypothesis: the id is syntactically valid under the @pattern and a sibling step of the same fixture (task#3, a different published id) is served 200, so the emulator's package catalog simply has no record for this published id and its handler turns the lookup miss into a 400 rather than resolving the package.
Why: 94 recorded steps that depend on this package's history get an error instead of data; a client that discovered the id from the published catalog cannot read its versions at all, and the 400 it does get is both the wrong status and the wrong error class for an unresolvable package (AWS uses 409 ResourceNotFoundException), so a client's not-found handling never triggers either.
Fix: the package-catalog state the GetPackageVersionHistory handler resolves PackageID against - every published package id must resolve to its version history; where an id genuinely does not exist the handler must refuse with ResourceNotFoundException at 409 rather than a 400.
Traces: opensearch-catalog-get-package-version-history#task#4 (cluster also covers task#5..task#28).

## Evidence
Cause 1 - divergence_key service=opensearch|DescribePackages|status=200->200, ~96 diverging $.PackageDetailsList[*] positions. e.g. $.PackageDetailsList[2]: missing (expected {'PackageID': 'pkg-68d12e77b00ef8112efef0da958e9ae1893578b8', 'PackageName': 'titaniam-lockbox', 'PackageType': 'ZIP-PLUGIN', 'PackageDescription': 'Updated version 1.5.8 of Opensearch 2.15 plugin', 'EngineVersion': 'OpenSearch_2.15', 'PackageOwner': 'Portal26', 'AvailablePluginProperties': {'Description': 'Use Encrypted FS provided by titaniam', 'UncompressedSizeInBytes': 9797125, ...}, 'AvailablePackageConfiguration': {'LicenseFilepath': 'config/license.json', 'LicenseRequirement': 'REQUIRED', 'ConfigurationRequirement': 'REQUIRED', 'RequiresRestartForConfigurationUpdate': True}}, got the same PackageID/PackageName with 'PackageDescription': "Titaniam Lockbox for OpenSearch keeps indexed data encrypted while it is searched, ...", 'EngineVersion': 'OpenSearch_2.13', no 'PackageOwner', 'AvailablePluginProperties': {'Description': "Titaniam Lockbox for OpenSearch keeps indexed data encrypted while it is searched, ...", 'UncompressedSizeInBytes': 282122240, ...}, 'AvailablePackageConfiguration': {'LicenseFilepath': 'titaniam/lockbox/licenses/lockbox-license.xml', ...}).

Cause 2 - divergence_key service=opensearch|GetPackageVersionHistory|status=200->200, keys $.PackageVersionHistoryList[0..3]. e.g. [0]: expected PluginProperties {'Description': 'Use Encrypted FS provided by titaniam', 'UncompressedSizeInBytes': 9797125} and PackageConfiguration.LicenseFilepath 'config/license.json'; got the emulator paragraph, UncompressedSizeInBytes 282122240 and LicenseFilepath 'titaniam/lockbox/licenses/lockbox-license.xml'. [1] (v3): expected UncompressedSizeInBytes 9793794, got the same 282122240.

Cause 3 - divergence_key service=opensearch|GetPackageVersionHistory|status=200->400, keys status, $.PackageID, $.PackageVersionHistoryList; affected_count 94 (steps task#4..task#28 of fixture opensearch-catalog-get-package-version-history and siblings). detail: 'status: expected 200, got 400; $.PackageID: missing (expected pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1, got None); $.PackageVersionHistoryList: missing (expected [{'PackageVersion': 'v6', ...}, {'PackageVersion': 'v5', ...}, ...], got None)'. The sibling step task#3 of the same fixture resolves a different published id (pkg-68d12e77b00ef8112efef0da958e9ae1893578b8) with 200, so the refusal is id-specific, not an operation-wide failure.

Note on values: the concrete package ids, descriptions, sizes and license paths above are the recorded corpus' values, quoted to show WHICH fields diverge. The requirement is that the published package catalog's membership and per-entry/per-version metadata be served verbatim and that every published PackageID resolve on the history read - not that these literal strings be hard-coded.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Cause 1: replay fixture `opensearch-catalog-describe-packages` step `task#1` - POST /2021-01-01/packages/describe answers 200 with rewritten PackageDescription / AvailablePluginProperties.Description, a different EngineVersion and UncompressedSizeInBytes, a different AvailablePackageConfiguration.LicenseFilepath and no PackageOwner on the asserted entries.
4. Cause 2: replay fixture `opensearch-catalog-get-package-version-history` step `task#3` - GET /2021-01-01/packages/{PackageID}/history answers 200 whose rows carry the same rewritten plugin metadata on every version.
5. Cause 3: replay fixture `opensearch-catalog-get-package-version-history` step `task#4` - GET /2021-01-01/packages/pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1/history answers 400 with no PackageID and no PackageVersionHistoryList, where the recording has 200 and the full history; steps task#5..task#28 of the same fixture reproduce it.
6. All three re-replay green only when the package catalog serves the published metadata verbatim and every published PackageID resolves to its version history (with 409 ResourceNotFoundException reserved for ids that genuinely do not exist).
