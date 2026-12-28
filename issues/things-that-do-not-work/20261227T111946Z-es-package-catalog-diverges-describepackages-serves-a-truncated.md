Issue-Source: trace-sweep-divergence
Issue-Trace: es-catalog-describe-packages
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-catalog-describe-packages es-catalog-get-package-version-history
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: f8e009abcfc36b07031a901e1ea37f33d29934b1

# es package catalog diverges: DescribePackages serves a truncated, rewritten catalog and a published PackageID's history is refused 400 (2 causes)

> _Note: this issue was identified against the code base at commit `f8e009abcfc36b07031a901e1ea37f33d29934b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePackages

## Description
The legacy Elasticsearch Service (`es`) published-package plane answers from a package catalog the emulator authored itself rather than from the published one: the list DescribePackages returns is far shorter than the published catalog and the entries it does return carry emulator-written metadata, and a published PackageID that is absent from that catalog has its version history refused with a 400 instead of being served 200. Both clusters read the same package-catalog source, so they are bundled as one root-cause family. 2 causes follow; a fixer must close both before submitting.

Related but NOT covering (named for the fixer, not duplicates): the open issue `20261227T085101Z-opensearch-package-catalog-reads-serve-emulator-authored-metadata.md` describes the same family of faults on the `opensearch` service (fixtures `opensearch-catalog-*`, uri prefix /2021-01-01/, and an output shape that additionally carries EngineVersion/PluginProperties/PackageOwner). It is a different service, a different model and different fixtures; the replay marks both clusters here unowned, so this issue is required in addition to it. If the two planes share one catalog store in the emulator, fixing that store may close both — but the `es` fixtures below are what gate THIS issue.

Cause 1 of 2 — DescribePackages returns a truncated package list whose surviving entries carry rewritten descriptions (fixture `es-catalog-describe-packages`, step `task#1`).
AWS: Smithy (com.amazonaws.elasticsearchservice#AmazonElasticsearchService): DescribePackages POST /2015-01-01/packages/describe, code 200, input {Filters: DescribePackagesFilterList, MaxResults @range max 100 default 0, NextToken}, output {PackageDetailsList, NextToken}, @paginated(inputToken NextToken, outputToken NextToken, pageSize MaxResults). PackageDetails members: PackageID, PackageName (@length 3-28, @pattern ^[a-z][a-z0-9\-]+$), PackageType (enum), PackageDescription (@length 0-1024, doc 'User-specified description of the package'), PackageStatus (enum COPYING/COPY_FAILED/AVAILABLE/DELETING/DELETE_FAILED), CreatedAt, LastUpdatedAt, AvailablePackageVersion, ErrorDetails. An unfiltered describe returns every package visible to the caller, one PackageDetails per package/engine build, with each package's own stored description served verbatim; the recording shows 98 entries. Recorded behavior only for the catalog's exact membership and values.
Emulator: 200 with the correct wire shape, but the list stops after position 2 — $.PackageDetailsList[3] through [97] are absent (expected an entry, 'got None'), roughly 96 of 98 positions missing — and the entries that are present substitute emulator-authored prose for PackageDescription. At position [2] the published description for the ZIP-PLUGIN build of `titaniam-lockbox` is a short per-build line naming the plugin version and the engine release it targets; the emulator serves a multi-sentence marketing paragraph about searching over encrypted data instead. PackageID, PackageName, PackageType, PackageStatus, CreatedAt, LastUpdatedAt, AvailablePackageVersion and ErrorDetails agree at that position, which shows the divergence is the catalog record's content and membership, not the serializer.
Why: a client that enumerates packages to pick one to associate with a domain sees only a handful of the packages that exist, so it cannot find or associate the rest at all — and there is no NextToken continuation to recover them, since the shortfall is in the catalog and not in a page boundary. For the entries it does see, the description is not the published one, so a client that selects a build by the engine release named in its description (the only place that distinction appears in this model's PackageDetails — unlike the opensearch model, `es` PackageDetails has no EngineVersion member) picks a package built for the wrong engine release.
Fix: the `es` package-catalog state the DescribePackages handler reads — both its membership (every published package must be present, and pagination must then page over the full set) and the per-entry PackageDescription it stores. Not the serializer: the wire shape and the other members are already correct.
Traces: es-catalog-describe-packages#task#1.

Cause 2 of 2 — a published PackageID's version history is refused 400 instead of served 200 (fixture `es-catalog-get-package-version-history`, step `task#4`; the cluster covers 94 steps, task#4 through task#28 of this fixture and siblings).
AWS: Smithy: GetPackageVersionHistory GET /2015-01-01/packages/{PackageID}/history, code 200, input {PackageID @required @httpLabel, MaxResults @httpQuery maxResults @range max 100, NextToken @httpQuery nextToken}, output {PackageID, PackageVersionHistoryList, NextToken}; PackageVersionHistory members PackageVersion, CommitMessage (@length 0-160), CreatedAt. Modelled errors: AccessDeniedException(403), BaseException(400, httpError defaulted), InternalException(500), ResourceNotFoundException(409 per its @httpError trait; its own doc prose says 'Gives http status code of 400'), ValidationException(400). For a package that exists AWS answers 200, echoing the requested PackageID and listing one row per version, newest first; the recording asserts the full v6..v1 history for the requested id. For an id that does not resolve the modelled refusal is ResourceNotFoundException — never a bare 400 with no body members.
Emulator: 400 with none of the output members present ($.PackageID missing, $.PackageVersionHistoryList missing). Hypothesis: the requested id is one a published-catalog read hands out but the emulator's own catalog has no record for (see cause 1's missing entries), and the handler turns that lookup miss into a 400 rather than resolving the package — a sibling step of the same fixture resolves a different published id successfully, so the refusal is id-specific rather than operation-wide.
Why: 94 recorded steps that read this package's version history get an error instead of data, so a client that discovered the id from the catalog cannot read its versions, cannot compare versions to decide an upgrade, and cannot page the history at all. The 400 is also the wrong refusal class even for an id that genuinely does not exist — AWS models that as ResourceNotFoundException — so a client's not-found branch never runs and it reports a malformed-request failure for a package that is simply absent.
Fix: the `es` package-catalog state the GetPackageVersionHistory handler resolves PackageID against — every published package id must resolve to its version history; a handler lookup miss must become ResourceNotFoundException per the model, not a bodiless 400.
Traces: es-catalog-get-package-version-history#task#4 (cluster also covers task#5..task#28, affected_count 94).

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false, /__admin/health 200). Both clusters report stub_path "" and owned_by [] — neither is blocked by an unimplemented operation nor owned by an open issue.

Cause 1 — divergence_key `service=es|DescribePackages|status=200->200|keys=$.PackageDetailsList[2],$.PackageDetailsList[3],...,$.PackageDetailsList[97]`, verdict mismatch, expected_status 200, actual_status 200, fixture_id es-catalog-describe-packages, step_key task#1, affected_count 1. detail excerpt:
  $.PackageDetailsList[2]: missing (expected {'PackageID': 'pkg-68d12e77b00ef8112efef0da958e9ae1893578b8', 'PackageName': 'titaniam-lockbox', 'PackageType': 'ZIP-PLUGIN', 'PackageDescription': 'Updated version 1.5.8 of Opensearch 2.15 plugin', 'PackageStatus': 'AVAILABLE', 'CreatedAt': 1730976856.148, 'LastUpdatedAt': 1746783209.179, 'AvailablePackageVersion': 'v4', 'ErrorDetails': None}, got the same PackageID/PackageName/PackageType/PackageStatus/CreatedAt/LastUpdatedAt/AvailablePackageVersion/ErrorDetails with 'PackageDescription': "Titaniam Lockbox for OpenSearch keeps indexed data encrypted while it is searched, so that exact, wildcard and range queries run over ciphertext rather than over decrypted content, and the keys that unlock it stay under the data owner's control.")
  $.PackageDetailsList[3]: missing (expected {'PackageID': 'pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1', 'PackageName': 'titaniam-lockbox', 'PackageDescription': 'Updated version 1.5.8 of Opensearch 2.17 plugin', 'AvailablePackageVersion': 'v6', ...}, got None)
  $.PackageDetailsList[4]: missing (expected {'PackageID': 'pkg-a01c882a3242235db350b07818ec320274ddfbc3', 'PackageDescription': 'Lockbox plugin for OpenSearch 3.1 - version 1.7.3', 'AvailablePackageVersion': 'v2', ...}, got None)
  $.PackageDetailsList[5]: missing (expected {'PackageID': 'pkg-a01c...', 'PackageDescription': 'Babel Street Match Plugin for OpenSearch ...', ...}, got None)
  ... the key list runs to $.PackageDetailsList[97]; every position from [3] up got None, i.e. the emulator's list ends where the published one continues.

Cause 2 — divergence_key `service=es|GetPackageVersionHistory|status=200->400|keys=$.PackageID,$.PackageVersionHistoryList,status`, verdict mismatch, expected_status 200, actual_status 400, fixture_id es-catalog-get-package-version-history, step_key task#4, affected_count 94 (affected lists es-catalog-get-package-version-history#task#4 .. #task#28). detail:
  status: expected 200, got 400
  $.PackageID: missing (expected 'pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1', got None)
  $.PackageVersionHistoryList: missing (expected [{'PackageVersion': 'v6', 'CommitMessage': None, 'CreatedAt': 1746784732.147}, {'PackageVersion': 'v5', ..., 'CreatedAt': 1746770953.205}, {'PackageVersion': 'v4', ..., 'CreatedAt': 1746770652.489}, {'PackageVersion': 'v3', ..., 'CreatedAt': 1746689964.889}, {'PackageVersion': 'v2', ..., 'CreatedAt': 1744292369.13}, {'PackageVersion': 'v1', ..., 'CreatedAt': 1738753322.693}], got None)
  The 400 body carries no modelled output member at all; the requested id is the same one cause 1 shows missing from the emulator's DescribePackages list at position [3].

Model consulted: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json — DescribePackages, GetPackageVersionHistory, PackageDetails, PackageVersionHistory, ResourceNotFoundException.

Note on values: the concrete package ids, descriptions, versions and timestamps above are the recorded corpus' values, quoted only to show WHICH entries and WHICH fields diverge. The requirement is that the published catalog's membership and each entry's stored PackageDescription be served verbatim and that every published PackageID resolve on the history read — not that these literal strings or timestamps be hard-coded.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Cause 1: replay fixture `es-catalog-describe-packages`, step `task#1` — POST /2015-01-01/packages/describe answers 200 with a PackageDetailsList that ends after position [2] (positions [3]..[97] absent) and whose position [2] carries an emulator-authored multi-sentence PackageDescription instead of the published per-build description. No NextToken recovers the missing entries.
4. Cause 2: replay fixture `es-catalog-get-package-version-history`, step `task#4` — GET /2015-01-01/packages/pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1/history answers 400 with neither PackageID nor PackageVersionHistoryList, where the recording has 200 and the full v6..v1 history. Steps task#5..task#28 of the same fixture reproduce it (94 steps in the cluster); a sibling step of the same fixture that requests a different published id is served 200, confirming the refusal is id-specific.
5. Both re-replay green only when (a) DescribePackages serves the published catalog's full membership with each entry's own stored PackageDescription, and (b) every published PackageID resolves to its version history on GET /2015-01-01/packages/{PackageID}/history, with ResourceNotFoundException (not a bodiless 400) reserved for ids that genuinely do not exist.
