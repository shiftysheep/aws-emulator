Issue-Source: trace-sweep-divergence
Issue-Trace: es-catalog-describe-packages
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-catalog-describe-packages es-catalog-get-package-version-history es-package-description-length-bound
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|DescribePackages|2xx->2xx|$.PackageDetailsList[*]
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|$.PackageID
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|$.PackageVersionHistoryList
Issue-Key: es|GetPackageVersionHistory|2xx->4xx|status
Issue-Key: es|DeletePackage|4xx->4xx|$.message
Issue-Key: es|DeletePackage|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: es|DeletePackage|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: f8b05c3e34e2b35c70f3ed46eea0ad0f0b28c2c8

# es package catalog reads and package not-found refusals diverge from AWS (3 causes)

> _Note: this issue was identified against the code base at commit `f8b05c3e34e2b35c70f3ed46eea0ad0f0b28c2c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePackages

## Description
Three net-new divergences on the elasticsearchservice (es) package surface. Two of them are the same unseeded-catalog defect seen from two operations (the account-visible package catalog the emulator serves holds only a couple of entries, so catalog packages cannot be described or have their version history read), and the third is the not-found refusal DeletePackage serves for an unresolvable PackageID. THREE separate causes must be closed before this issue is fixed.

Cause 1 of 3: DescribePackages serves a near-empty package catalog (fixture es-catalog-describe-packages, step task#1).
AWS: recorded behavior only — the Smithy model (DescribePackages, POST /2015-01-01/packages/describe, output PackageDetailsList, MaxResults @range max 100, paginated on NextToken) does not enumerate catalog content, so the requirement is what the recording shows: an unfiltered DescribePackages for the account answers status 200 with a PackageDetailsList holding the whole account-visible plugin catalog — ~92 PackageDetails entries in the recording, including several distinct PackageIDs sharing one PackageName (multiple 'titaniam-lockbox' ZIP-PLUGIN packages, one per OpenSearch/Elasticsearch engine line) as well as other published plugins such as 'babel-street-match'. Each entry carries PackageID, PackageName, PackageType, PackageStatus, PackageDescription, AvailablePackageVersion, CreatedAt, LastUpdatedAt and ErrorDetails. The particular ids, descriptions and epoch timestamps in the recording are filler for those slots, not requirements; the requirement is that the catalog of published packages is present and that each entry is fully populated.
Emulator: answers 200 but the list stops after the first two entries — every element from PackageDetailsList[2] through PackageDetailsList[91] is missing (replay reports each index as 'missing (expected {...}, got None)'), i.e. the published package catalog behind DescribePackages is essentially unseeded.
Why: a client enumerating the packages it may associate with a domain sees almost nothing, so plugin-selection flows have no candidates; any subsequent AssociatePackage / GetPackageVersionHistory / DescribePackages-with-filter call keyed on an id discovered here has nothing to name, and pagination over the catalog never produces more than one short page.
Fix: the es package state/seed data that backs DescribePackages — the published package catalog must be populated with the full set of account-visible packages (one entry per published package/engine line), and DescribePackages' handler must project every stored package, not a truncated slice.
Traces: es-catalog-describe-packages#task#1.

Cause 2 of 3: GetPackageVersionHistory 404s for a catalog package instead of returning its version history (fixture es-catalog-get-package-version-history, step task#3; 89 affected steps).
AWS: Smithy: GetPackageVersionHistory, GET /2015-01-01/packages/{PackageID}/history, required httpLabel PackageID, output PackageID + PackageVersionHistoryList (+ NextToken), errors AccessDeniedException(403), BaseException(400, defaulted), InternalException(500), ResourceNotFoundException(409), ValidationException(400) — note the es model binds ResourceNotFoundException to 409, never 404. The recording shows a history read for a published catalog package answering status 200 with $.PackageID echoing the requested id and $.PackageVersionHistoryList holding one PackageVersionHistory per version, newest first, each with PackageVersion, CreatedAt and CommitMessage (null where the version carries no commit message).
Emulator: answers status 404 with no body members at all — $.PackageID and $.PackageVersionHistoryList are both missing. The requested PackageID is one of the catalog packages Cause 1 shows the emulator does not hold, so the lookup misses; and even for a genuinely absent package 404 is not a status this operation models.
Why: a client reading the version history of a published package — to pick a PackageVersion for AssociatePackage or to check for an upgrade — is told the package does not exist, and gets a status outside the operation's modeled error set, so SDK error classification cannot place it. 89 replayed steps hit this.
Fix: the es package state/seed data (same catalog as Cause 1) must hold a version history per published package, and GetPackageVersionHistory's handler/error mapping must resolve the requested PackageID against it and answer 200; the residual not-found path must use the modeled error class/status rather than 404.
Traces: es-catalog-get-package-version-history#task#3 (cluster of 89 steps, task#3..task#27 and the rest of the fixture's history reads).

Cause 3 of 3: DeletePackage's not-found refusal uses the wrong status and interpolates the PackageID into AWS's fixed message (fixture es-package-description-length-bound, step task#7).
AWS: Smithy: DeletePackage, DELETE /2015-01-01/packages/{PackageID}, errors AccessDeniedException(403), BaseException(400, defaulted), ConflictException(409), InternalException(500), ResourceNotFoundException(409), ValidationException(400). The recording shows a DeletePackage naming a PackageID that does not resolve answering status 400 with $.message exactly 'Package not found.' — the whole message is fixed text with NO variable part: the requested id is not interpolated, and the errortype header is not asserted by the fixture.
Emulator: answers status 404 with $.message 'Package not found: <PackageID>' and $headers.x-amzn-errortype 'ResourceNotFoundException' — a status the operation does not model at all (es binds ResourceNotFoundException to 409, and the recorded refusal for this condition is 400), plus the requested id appended to AWS's fixed sentence.
Why: a client branching on 4xx status takes the not-found arm where AWS reports a 400 client refusal, and a client or test matching AWS's documented message text 'Package not found.' never matches because of the trailing ': <id>'. The pattern is the same family as open issue 20261209T192748Z-es-refusal-responses-carry-the-wrong-status-error.md (wrong status/class/message on es refusals), but that issue carries none of this replay key.
Fix: DeletePackage's handler error mapping — the unresolvable-PackageID branch must raise the refusal the recording shows (status 400) carrying the fixed message 'Package not found.' with nothing appended.
Traces: es-package-description-length-bound#task#7.

None of the three is covered by an open issue: the replay marked each with an empty owned_by and no blocking stub. The catalog faults in Causes 1 and 2 REOPEN ground previously closed as 20261105T143643Z-es-package-and-version-catalogs-are-unseeded-describepackages.md (status fixed), and a resolved issue never covers a live failure. Open es issue 20261212T031317Z-es-domain-and-package-write-responses-report-values.md owns the DeletePackage AvailablePackageVersion divergence, which is a different cause and is excluded here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 280 steps, 122 passed, 158 mismatched, score 43.6%).

Cause 1 — es-catalog-describe-packages#task#1, DescribePackages, expected status 200 / actual 200:
  $.PackageDetailsList[2]: missing (expected {'AvailablePackageVersion': 'v4', 'CreatedAt': ..., 'ErrorDetails': None, 'LastUpdatedAt': ..., 'PackageDescription': 'Updated version 1.5.8 of Opensearch 2.15 plugin', 'PackageID': 'pkg-68d12e77...', 'PackageName': 'titaniam-lockbox', 'PackageStatus': 'AVAILABLE', 'PackageType': 'ZIP-PLUGIN'}, got None)
  $.PackageDetailsList[3] .. $.PackageDetailsList[91]: all missing in the same way (other titaniam-lockbox engine lines, babel-street-match, and the rest of the published catalog). The emulator returned only the first two entries.

Cause 2 — es-catalog-get-package-version-history#task#3, GetPackageVersionHistory:
  expected status 200, actual 404
  $.PackageID: missing (expected the requested 'pkg-68d12e77...', got None)
  $.PackageVersionHistoryList: missing (expected [{'PackageVersion': 'v4', 'CreatedAt': ..., 'CommitMessage': None}, {'PackageVersion': 'v3', ...}, {'PackageVersion': 'v2', 'CommitMessage': 'Version 1.4.5 of the plugin deprecates the index.codec setting'}, {'PackageVersion': 'v1', ...}], got None)
  cluster affects 89 steps (es-catalog-get-package-version-history#task#3 through #task#27 and the remaining history reads in that fixture).

Cause 3 — es-package-description-length-bound#task#7, DeletePackage:
  expected status 400, actual 404
  expected $.message: 'Package not found.'  (entire message is fixed text; no id interpolated)
  actual   $.message: 'Package not found: pkg-c30157ba323069ec7acb9ba385acaa0f47c585a1'  (that id is this run's request value filling a slot AWS's message does not have)
  actual   $headers.x-amzn-errortype: 'ResourceNotFoundException' (not asserted by the fixture; the model binds that shape to 409, not 404)

Model evidence (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): DescribePackages POST /2015-01-01/packages/describe, output PackageDetailsList, paginated {inputToken NextToken, pageSize MaxResults}; GetPackageVersionHistory GET /2015-01-01/packages/{PackageID}/history, output PackageID + PackageVersionHistoryList; DeletePackage DELETE /2015-01-01/packages/{PackageID}; all three model ResourceNotFoundException with httpError 409 and ValidationException/BaseException with 400 — none of them models 404.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 and compare the steps below.
3. Cause 1: POST /2015-01-01/packages/describe (DescribePackages) with no filters -> observe PackageDetailsList carries only 2 entries where the recording has ~92 published packages. Fixture es-catalog-describe-packages, step task#1.
4. Cause 2: GET /2015-01-01/packages/{PackageID}/history (GetPackageVersionHistory) for a published catalog package id such as the 'titaniam-lockbox' pkg-68d12e77... -> observe 404 with an empty body instead of 200 with PackageID and the version history list. Fixture es-catalog-get-package-version-history, step task#3 (and the other 88 steps of that cluster).
5. Cause 3: DELETE /2015-01-01/packages/{PackageID} (DeletePackage) naming a PackageID that does not resolve -> observe 404 / x-amzn-errortype ResourceNotFoundException / 'Package not found: <id>' instead of 400 with the fixed message 'Package not found.'. Fixture es-package-description-length-bound, step task#7.
