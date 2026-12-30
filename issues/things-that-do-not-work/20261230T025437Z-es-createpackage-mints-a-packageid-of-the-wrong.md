Issue-Source: trace-sweep-divergence
Issue-Trace: es-associate-package-domain-name-length-bounds
Issue-Step: setup#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-associate-package-domain-name-length-bounds es-create-package-name-pattern es-create-package-type-case-enum
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|CreatePackage|2xx->2xx|$.PackageDetails.PackageID
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 6f87acc96f630f0495ebc6f1871e63c549a98526

# es CreatePackage mints a PackageID of the wrong shape

> _Note: this issue was identified against the code base at commit `6f87acc96f630f0495ebc6f1871e63c549a98526`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePackage

## Description
Cause 1 of 1 — CreatePackage answers 200 with the right wire shape, but the identifier it mints for the new package does not have the shape AWS's CreatePackage identifiers have, so the response fails the fixture's shape assertion on $.PackageDetails.PackageID (fixture `es-associate-package-domain-name-length-bounds`, step `setup#3`; the same cluster is reproduced by two further fixtures' setup/task steps).
AWS: Smithy (com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015): CreatePackage POST /2015-01-01/packages, success code 200, input {PackageName @required @length 3..28 @pattern ^[a-z][a-z0-9\-]+$, PackageType @required (enum), PackageDescription @length 0..1024, PackageSource @required}, output {PackageDetails}. PackageDetails.PackageID targets the plain string shape PackageID, documented as 'Internal ID of the package' — the model puts NO length or pattern constraint on it, so the required form is recorded behavior only: the corpus asserts PackageID by SHAPE (the fixture carries a shape assertion, reported as '<shaped-not-asserted>', not a literal id), and the id the emulator returns does not satisfy it. AWS mints the id itself and the caller must round-trip it verbatim into AssociatePackage/GetPackageVersionHistory/DescribePackages. Hypothesis: AWS's CreatePackage ids are short service-minted identifiers (the form the ES/OpenSearch console shows, a letter followed by digits), distinct from the 'pkg-'-prefixed ids carried by AWS-published catalog packages that the `es-catalog-*` fixtures read; the recording only establishes that the emulator's form is not AWS's.
Emulator: 200 with a PackageID of the form 'pkg-' followed by 40 lowercase hex characters — i.e. a digest-shaped identifier derived from the request rather than a service-minted id of the recorded shape. The rest of PackageDetails is not reported as diverging at this step, which locates the fault in id minting, not in the serializer or the stored record.
Why: PackageID is an opaque handle, so a client never parses it — but it is persisted, logged, embedded in URIs (/2015-01-01/packages/associate/{PackageID}/{DomainName}, /2015-01-01/packages/{PackageID}/history) and compared against ids obtained from DescribePackages. A client validating ids against the service's form (console regexes, URI-length assumptions, stored-column widths) rejects or truncates the emulator's 44-character digest, and because the id is a digest of the request a repeated create produces the SAME id where AWS mints a fresh one per package, so a client cannot distinguish two packages created with identical inputs.
Fix: the CreatePackage handler's identifier minting in the `es` package state — mint a service-shaped, per-package-unique PackageID of the recorded form instead of a 'pkg-'-prefixed digest of the request.
Traces: es-associate-package-domain-name-length-bounds#setup#3 (cluster also covers es-create-package-name-pattern#task#5 and es-create-package-type-case-enum#task#5).

Related but NOT covering (named for the fixer, not duplicates): the open `es` issue `20261227T111946Z-es-package-catalog-diverges-describepackages-serves-a-truncated.md` covers the READ side of the package catalog (DescribePackages membership/descriptions and GetPackageVersionHistory refusals) for AWS-published packages; it says nothing about the id minted by CreatePackage, and the replay marks this cluster owned_by [].

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false, /__admin/health answered 200). Cluster reports stub_path "" and owned_by [].

divergence_key `service=es|CreatePackage|status=200->200|keys=$.PackageDetails.PackageID`, verdict mismatch, expected_status 200, actual_status 200, fixture_id es-associate-package-domain-name-length-bounds, step_key setup#3, affected_count 3 (affected: es-associate-package-domain-name-length-bounds#setup#3, es-create-package-name-pattern#task#5, es-create-package-type-case-enum#task#5). detail:
  $.PackageDetails.PackageID: value_mismatch (expected '<shaped-not-asserted>', got 'pkg-c30157ba323069ec7acb9ba385acaa0f47c585a1')
The expected side is a shape assertion rather than a literal id (the recorded id of a freshly created package is per-run), and the emulator's 'pkg-' + 40-hex value does not satisfy it. Only this one key diverges at the step: status 200 and every other PackageDetails member agree.

Model consulted: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json — CreatePackage (POST /2015-01-01/packages, code 200), PackageDetails, PackageID (plain string, no length/pattern constraint), AssociatePackage and GetPackageVersionHistory (which take PackageID as an @httpLabel).

Note on values: 'pkg-c30157ba323069ec7acb9ba385acaa0f47c585a1' is one run's emulator output, quoted to show the FORM (a 'pkg-' prefix plus a 40-character hex digest). The requirement is the identifier's shape and its per-package uniqueness, not any literal id — no recorded id can be asserted literally for a package created during the run.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Replay fixture `es-associate-package-domain-name-length-bounds`, step `setup#3` — POST /2015-01-01/packages with a legal PackageName/PackageType/PackageSource. The 200 body's $.PackageDetails.PackageID comes back as 'pkg-' + 40 hex characters and fails the step's shape assertion on that member.
4. Fixtures `es-create-package-name-pattern` (step `task#5`) and `es-create-package-type-case-enum` (step `task#5`) reproduce the same cluster.
5. Issue two CreatePackage calls with identical inputs: the emulator returns the same PackageID for both, showing the id is derived from the request rather than minted per package.
6. The cluster re-replays green only when CreatePackage mints a service-shaped, per-package-unique PackageID that satisfies the fixture's shape assertion and round-trips through /2015-01-01/packages/associate/{PackageID}/{DomainName} and /2015-01-01/packages/{PackageID}/history.
