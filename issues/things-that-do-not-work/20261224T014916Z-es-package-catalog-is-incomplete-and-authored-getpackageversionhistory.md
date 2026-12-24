Issue-Source: trace-sweep-divergence
Issue-Trace: es-catalog-get-package-version-history
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-catalog-get-package-version-history es-catalog-describe-packages
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|status
Issue-Key: es|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: c4e28b9fc0bab26e15fea320d8c8a66ea98e00f8

# es package catalog is incomplete and authored: GetPackageVersionHistory refuses recorded PackageIDs with 400 and DescribePackages serves wrong, truncated rows

> _Note: this issue was identified against the code base at commit `c4e28b9fc0bab26e15fea320d8c8a66ea98e00f8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionHistory

## Description
The Elasticsearch Service (es) package catalog the emulator serves is not the catalog the service publishes: the catalog it holds is far shorter than AWS's and the few rows it does hold are emulator-authored, so most package IDs AWS publishes cannot be described or read at all. 2 causes, both rooted in the same seeded package state shared by the DescribePackages and GetPackageVersionHistory handlers.

Cause 1 of 2: GetPackageVersionHistory refuses, with HTTP 400, package IDs the service answers 200 for.
  AWS: Smithy (com.amazonaws.elasticsearchservice): GetPackageVersionHistory GET /2015-01-01/packages/{PackageID}/history, success code 200; input PackageID @httpLabel @required, MaxResults @httpQuery maxResults (range max 100), NextToken @httpQuery nextToken; output PackageID + PackageVersionHistoryList (+NextToken), paginated. PackageVersionHistory members: PackageVersion, CommitMessage (@length 0..160), CreatedAt (timestamp, documented as 'creation time of the package version'). Modeled errors: ValidationException (400), BaseException (400), ResourceNotFoundException (409), AccessDeniedException (403), InternalException (500) — note that even a genuinely unknown package is a 409 ResourceNotFoundException in this model, never a bare 400. For a pkg-<hex> id held by the account's package catalog, AWS answers 200 echoing that same PackageID and one PackageVersionHistoryList entry per published version.
  Emulator: HTTP 400 with no PackageID and no PackageVersionHistoryList for those catalog ids — replay reports 'status: expected 200, got 400', '$.PackageID: missing' and '$.PackageVersionHistoryList: missing', clustered over 94 steps of the fixture (task#4 through task#28 and peers). The handler simply does not hold the package, and the refusal it emits is neither the modeled 200 nor the modeled 409/ResourceNotFoundException shape.
  Why: the normal catalog workflow — enumerate packages with DescribePackages, then walk each package's version history to pick a version to associate with a domain — gets a 400 for nearly the whole catalog instead of a version list, and gets no modeled error code it could branch on either, so version selection and pagination over the catalog are unusable.
  Fix: the es GetPackageVersionHistory handler and the seeded package-catalog state it reads (the package state the describe/history handlers share) — every package id DescribePackages publishes must resolve to a version history, and an id that truly is absent must take the modeled ResourceNotFoundException path rather than a bare 400.
  Traces: es-catalog-get-package-version-history#task#4 (representative; 94 affected steps).

Cause 2 of 2: DescribePackages returns a truncated catalog whose rows carry emulator-authored content.
  AWS: Smithy: DescribePackages POST /2015-01-01/packages/describe, success code 200, output PackageDetailsList (+NextToken), paginated, MaxResults range max 100. PackageDetails members: PackageID, PackageName (@length 3..28, @pattern ^[a-z][a-z0-9\-]+$), PackageType, PackageDescription (@length 0..1024, documented 'user-specified description of the package'), PackageStatus, CreatedAt, LastUpdatedAt, AvailablePackageVersion, ErrorDetails. Recorded behavior only for the row content and order: the service publishes one row per catalog package, each with the vendor/owner-supplied PackageDescription for that package version and that package's own CreatedAt/LastUpdatedAt, in a fixed catalog order, and a single package name may appear multiple times, once per published package id.
  Emulator: the list is both shorter and differently populated. For the one shared PackageID the emulator does hold, it serves a long emulator-authored paragraph in place of the recorded short per-version PackageDescription, and different CreatedAt/LastUpdatedAt values; every later row the service publishes is absent entirely ('got None'), so the mismatch covers PackageDetailsList indices 2 through 97. Because the positions also shift, a client indexing a page positionally reads a different package than the service returns at that index.
  Why: a client that renders the package description, picks a package version by its publication timestamps, or indexes the page positionally reads values the service never published; and because the rows are missing, the ids it would then feed to GetPackageVersionHistory/AssociatePackage do not exist in the emulator at all (cause 1).
  Fix: the es DescribePackages serializer and the seeded package-catalog data it projects — the catalog must hold every published package id with the service's own description and timestamps, in the service's order.
  Traces: es-catalog-describe-packages#task#1.

Related open issues that do NOT cover these clusters: 20261220T042237Z-opensearch-package-catalog-diverges-from-aws-describepackages-and.md files the same shape of defect against the separate opensearch service (/2021-01-01 API) and 20261220T061313Z-es-getpackageversionhistory-serves-version-rows-whose-createdat-comes.md owns only the es per-version CreatedAt mismatch on the one package the emulator does hold (fixture step task#3) — neither covers the 400-refusal cluster or the truncated/authored DescribePackages catalog filed here.

The concrete ids, descriptions and timestamps quoted under Evidence are the recording's values filling the shape; the requirement is that the catalog rows and per-version metadata are the service's own and that every published id resolves, not that any particular id, string or timestamp is reproduced.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health answered 200; steps_total 289, passed 134, mismatched 155, score 46.4%).

- es-catalog-get-package-version-history#task#4 — GetPackageVersionHistory: expected status 200, got 400. detail: 'status: expected 200, got 400'; '$.PackageID: missing (expected pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1, got None)'; '$.PackageVersionHistoryList: missing (expected [{CommitMessage: None, CreatedAt: 1746784732.147, PackageVersion: v6}, {... v5}, {... v4}, {... v3}, {... v2}, {CommitMessage: None, CreatedAt: 1738753322.693, PackageVersion: v1}], got None)'. affected_count 94 (task#4..task#28 and peers). divergence_key service=es|GetPackageVersionHistory|status=200->400|keys=$.PackageID,$.PackageVersionHistoryList,status. Fixed text of the requirement: HTTP 200 with the requested PackageID echoed and one PackageVersionHistoryList entry per published version; the variable parts (the pkg-<hex> id, the version labels, the CreatedAt values) come from the request and the catalog state.

- es-catalog-describe-packages#task#1 — DescribePackages 200/200. detail: '$.PackageDetailsList[2]: missing (expected {PackageID: pkg-68d12e77b00ef8112efef0da958e9ae1893578b8, PackageName: titaniam-lockbox, PackageType: ZIP-PLUGIN, PackageDescription: "Updated version 1.5.8 of Opensearch 2.15 plugin", PackageStatus: AVAILABLE, CreatedAt: 1730976856.148, LastUpdatedAt: 1746783209.179, AvailablePackageVersion: v4, ErrorDetails: None}, got the same PackageID/PackageName/PackageType but PackageDescription "Titaniam Lockbox for OpenSearch keeps indexed data encrypted while it is searched, ...", CreatedAt 1709146382.104, LastUpdatedAt 1744812906.457)'; '$.PackageDetailsList[3]: missing (expected {PackageID: pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1, PackageName: titaniam-lockbox, AvailablePackageVersion: v6, CreatedAt: 1738753322.693, ...}, got None)'; '$.PackageDetailsList[4]: missing (expected pkg-a01c882a3242235db350b07818ec320274ddfbc3 ..., got None)'; '$.PackageDetailsList[5]: missing ...' — continuing through index [97]. divergence_key service=es|DescribePackages|status=200->200|keys=$.PackageDetailsList[2]..[97]. Note pkg-6bfe2e78... is exactly the id cause 1's GetPackageVersionHistory then refuses with 400.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay fixture es-catalog-get-package-version-history, step task#4: GET /2015-01-01/packages/pkg-6bfe2e781e6b9efb63288ea2b94bc11995ce82f1/history — AWS answers 200 with PackageID echoed and a six-entry PackageVersionHistoryList; the emulator answers 400 with neither field. The same holds for task#5..task#28 and the other 94 affected steps, each naming a different catalog package id.
3. Replay fixture es-catalog-describe-packages, step task#1: POST /2015-01-01/packages/describe, and diff PackageDetailsList row-by-row against the recorded response — rows 2..97 diverge: row 2 carries an emulator-authored PackageDescription and different CreatedAt/LastUpdatedAt, and rows 3 onward are absent.
4. Confirm the two are the same state: take any PackageID the recording returns from step 3 and feed it to step 2's request path; the emulator 400s on every id it failed to publish.
