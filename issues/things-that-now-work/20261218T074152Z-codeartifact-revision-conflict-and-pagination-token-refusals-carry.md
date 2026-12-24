Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-get-package-version-asset-revision-and-namespace-validation
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-get-package-version-asset-revision-and-namespace-validation get-package-version-asset-revision-length-bound codeartifact-list-domains-page-size-and-token-length-edges codeartifact-list-domains-token-whitespace-pattern
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|ListDomains|4xx->4xx|$.message
Issue-Related: 20261218T074152Z-codeartifact-constraint-clauses-render-the-model-s-pattern.md
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact revision-conflict and pagination-token refusals carry emulator sentences instead of AWS's text

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionAsset

## Description
Two refusals answer the right status and error class but a message the emulator wrote itself rather than the service's text. Two causes, each with its own fixture step to re-replay.

Cause 1 of 2: GetPackageVersionAsset with a packageVersionRevision that is not the version's current revision.
AWS: Smithy GetPackageVersionAsset (GET /v1/package/version/asset) models ConflictException with httpError 409; 'packageVersionRevision' targets PackageVersionRevision. The recorded refusal body is "Requested versionRevision is not the latest versionRevision in package. versionRevision = '<requested>', packageVersionRevision = '<current>'." - fixed text 'Requested versionRevision is not the latest versionRevision in package. versionRevision = ' / "', packageVersionRevision = '" / "'.", with the requested revision taken from the request and the current revision read from the emulator's stored package version. The message names the two revisions only; it does not name the package or the version.
Emulator: same 409, but the body is its own sentence - 'Package version <package> <version> is at revision <current>, not the requested revision <requested>.' - a different template that names the package and version and reverses the two revision values.
Why: a client that parses or asserts on the conflict text to extract the current revision (then retries the read pinned to it) finds neither the 'versionRevision = ' nor the 'packageVersionRevision = ' key it expects, so the retry path written against AWS does not fire.
Fix: the ConflictException message construction in the GetPackageVersionAsset handler of the codeartifact crate.
Traces: codeartifact-get-package-version-asset-revision-and-namespace-validation#task#4 (also get-package-version-asset-revision-length-bound#task#5).

Cause 2 of 2: ListDomains with a nextToken that is well formed but not a token this listing issued.
AWS: Smithy ListDomains (POST /v1/domains) models ValidationException with httpError 400; 'nextToken' targets PaginationToken (@length min 1, max 2000, @pattern ^\S+$), so a token inside those bounds passes input validation and is then refused when it cannot be deserialized. The recorded body is the fixed sentence 'Error de-serializing the token.' - no variable part at all: the message never echoes the token.
Emulator: same 400, but the body is its own sentence 'nextToken is not a pagination token this service issued for this listing'.
Why: a client that distinguishes an expired/foreign pagination token from other validation failures by the message text (a common pattern for restarting a listing) never sees AWS's sentence, so the restart branch is never taken.
Fix: the pagination-token rejection path of the ListDomains handler / the shared pagination-token decoder in the codeartifact crate.
Traces: codeartifact-list-domains-page-size-and-token-length-edges#task#5 (also codeartifact-list-domains-token-whitespace-pattern#task#3).

No open issue carries these replay keys: the replay marked neither cluster owned, and 20261209T220620Z-codeartifact-validationexception-messages-diverge-from-aws-wording.md is RESOLVED, so it covers neither.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Status and error class match on both sides; only $.message diverges.

1) GetPackageVersionAsset - fixture codeartifact-get-package-version-asset-revision-and-namespace-validation, step task#4 (409 on both sides):
   expected "Requested versionRevision is not the latest versionRevision in package. versionRevision = '<requested>', packageVersionRevision = '<current>'."
   got      'Package version <package> <version> is at revision <current>, not the requested revision <requested>.'
   recorded instance: requested 'qqqq...' (50 q), current 'iuPIz9WZ/eUdrCGafRaMP0uxktK4KqpIDKOHG6wA+eM=' - those values fill the template, they are not part of it.
   divergence_key: service=codeartifact|GetPackageVersionAsset|status=409->409|keys=$.message

2) ListDomains - fixture codeartifact-list-domains-page-size-and-token-length-edges, step task#5 (400 on both sides):
   expected 'Error de-serializing the token.'
   got      'nextToken is not a pagination token this service issued for this listing'
   divergence_key: service=codeartifact|ListDomains|status=400->400|keys=$.message

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay codeartifact-get-package-version-asset-revision-and-namespace-validation step task#4: read an asset pinned to a revision that is not the version's current revision, and compare the 409 body's $.message against the recorded 'Requested versionRevision is not the latest versionRevision in package. versionRevision = ..., packageVersionRevision = ...' text.
3. Replay codeartifact-list-domains-page-size-and-token-length-edges step task#5: call ListDomains with a nextToken inside PaginationToken's bounds that this listing never issued, and compare the 400 body's $.message against the recorded 'Error de-serializing the token.'
