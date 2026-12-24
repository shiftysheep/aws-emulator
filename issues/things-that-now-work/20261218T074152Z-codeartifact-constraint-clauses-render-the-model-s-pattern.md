Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-asset-read-revision-whitespace-pattern
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-asset-read-revision-whitespace-pattern codeartifact-get-package-version-asset-domain-and-owner-length-bounds codeartifact-get-package-version-asset-name-length-bounds codeartifact-get-package-version-asset-revision-and-namespace-validation codeartifact-repository-endpoint-type-enum codeartifact-package-group-origin-restriction-mode-enum codeartifact-update-package-group-origin-domain-and-owner-length-edges
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|GetPackageVersionAsset|4xx->4xx|$.message
Issue-Key: codeartifact|GetRepositoryEndpoint|4xx->4xx|$.message
Issue-Key: codeartifact|UpdatePackageGroupOriginConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact constraint clauses render the model's pattern source and a re-sorted enum set instead of AWS's text

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionAsset

## Description
Where AWS's validation clause names the constraint it enforced, the emulator prints the constraint as it appears in the local Smithy model (regex source, enum member order) and in its own structural shape, so the 400 ValidationException message text diverges even though the status and the violation are right. Three causes; each has its own fixture step and must be re-replayed.

Cause 1 of 3: GetPackageVersionAsset, member 'packageVersionRevision' - the pattern clause prints the wrong regex source.
AWS: ValidationException httpError 400; the message is '1 validation error detected: ' + "Value '<revision>' at 'packageVersionRevision' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\p{C}\p{IsWhitespace}]+". Fixed text is the clause itself and the regex the SERVICE reports; the variable parts are the rejected value and the member name. Recorded behavior governs the regex text: the local Smithy model declares PackageVersionRevision @pattern ^\S+$, but the recorded AWS refusal reports [^\p{C}\p{IsWhitespace}]+ (the service's own non-control, non-whitespace pattern).
Emulator: same 400 and same clause, but it prints the model's source, '\S+', giving "... Member must satisfy regular expression pattern: \S+".
Why: a client or test that matches the refusal text - or a human reading it to learn which characters are allowed - is given a regex that is not the one the service publishes, and a fixture asserting AWS's text never matches.
Fix: the validation-message renderer for @pattern violations in the codeartifact crate's input validator (the centralized request walk's validate stage) - it must emit the service's published pattern text for the member, not the model's raw @pattern source.
Traces: codeartifact-asset-read-revision-whitespace-pattern#task#5.

Cause 2 of 3: GetRepositoryEndpoint, member 'endpointType' - the enum clause lists the values in the wrong order.
AWS: ValidationException httpError 400 with '1 validation error detected: ' + "Value '<value>' at 'endpointType' failed to satisfy constraint: Member must satisfy enum value set: [ipv4, dualstack]". The bracketed set is fixed text in the service's own declared order (ipv4 first, dualstack second); only the rejected value is taken from the request.
Emulator: the same clause with the set re-sorted alphabetically - '[dualstack, ipv4]' - matching the local model's member order (EndpointType values: dualstack, ipv4).
Why: a client comparing the refusal text, or a user reading the allowed-value list, sees a value set in an order no AWS response produces.
Fix: the enum-violation clause renderer in the same input validator - the value set must be emitted in the service's published order rather than sorted/model order.
Traces: codeartifact-repository-endpoint-type-enum#task#4.

Cause 3 of 3: UpdatePackageGroupOriginConfiguration, member 'restrictions' - a map-value enum violation is reported at the wrong path, in the wrong shape and with a re-sorted value set.
AWS: Smithy 'restrictions' targets a map whose value is a PackageGroupOriginRestrictionMode enum (ALLOW, ALLOW_SPECIFIC_REPOSITORIES, BLOCK, INHERIT); ValidationException httpError 400. AWS reports the violation against the MAP member and nests the value constraint: '1 validation error detected: ' + "Value '{<KEY>=<VALUE>}' at 'restrictions' failed to satisfy constraint: Map value must satisfy constraint: [Member must satisfy enum value set: [ALLOW, BLOCK, INHERIT, ALLOW_SPECIFIC_REPOSITORIES]]". Fixed text: the 'at 'restrictions'' path, the 'Map value must satisfy constraint: [...]' wrapper and the bracketed value set in the service's order; variable parts: the rendered map ({KEY=VALUE}) from the request.
Emulator: reports the violation against the synthesized per-entry path and omits the wrapper - "Value '<VALUE>' at 'restrictions.<KEY>' failed to satisfy constraint: Member must satisfy enum value set: [ALLOW, ALLOW_SPECIFIC_REPOSITORIES, BLOCK, INHERIT]" - with the value set in model/alphabetical order.
Why: a client that reads the member path out of the message to point a user at the offending field is handed 'restrictions.<KEY>', a path AWS never emits, and the allowed-value list is in the wrong order.
Fix: the map/collection-member violation renderer in the same input validator - a constraint failure on a map VALUE must be reported at the map member with the 'Map value must satisfy constraint: [...]' wrapper.
Traces: codeartifact-package-group-origin-restriction-mode-enum#task#3.

No open issue covers these three: the replay marked none of them owned; 20261209T220620Z-codeartifact-validationexception-messages-diverge-from-aws-wording.md is RESOLVED (so it covers nothing), and the open 20261209T220620Z-codeartifact-request-validation-is-skipped-or-mis-scoped.md owns steps where validation is skipped altogether, not these clause renderings.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. All three causes answer 400 on both sides; only $.message diverges.

1) GetPackageVersionAsset - fixture codeartifact-asset-read-revision-whitespace-pattern, step task#5:
   expected "1 validation error detected: Value 'rev one' at 'packageVersionRevision' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\p{C}\p{IsWhitespace}]+"
   got      "1 validation error detected: Value 'rev one' at 'packageVersionRevision' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+"
   divergence_key: service=codeartifact|GetPackageVersionAsset|status=400->400|keys=$.message
   (also codeartifact-asset-read-revision-whitespace-pattern#task#6, codeartifact-get-package-version-asset-domain-and-owner-length-bounds#task#5 and #task#7, codeartifact-get-package-version-asset-name-length-bounds#task#6, codeartifact-get-package-version-asset-revision-and-namespace-validation#task#6)

2) GetRepositoryEndpoint - fixture codeartifact-repository-endpoint-type-enum, step task#4 (also #task#5):
   expected "1 validation error detected: Value 'ipv6' at 'endpointType' failed to satisfy constraint: Member must satisfy enum value set: [ipv4, dualstack]"
   got      "... Member must satisfy enum value set: [dualstack, ipv4]"
   divergence_key: service=codeartifact|GetRepositoryEndpoint|status=400->400|keys=$.message

3) UpdatePackageGroupOriginConfiguration - fixture codeartifact-package-group-origin-restriction-mode-enum, step task#3 (also #task#4, codeartifact-update-package-group-origin-domain-and-owner-length-edges#task#4 and #task#5):
   expected "1 validation error detected: Value '{PUBLISH=DENY}' at 'restrictions' failed to satisfy constraint: Map value must satisfy constraint: [Member must satisfy enum value set: [ALLOW, BLOCK, INHERIT, ALLOW_SPECIFIC_REPOSITORIES]]"
   got      "1 validation error detected: Value 'DENY' at 'restrictions.PUBLISH' failed to satisfy constraint: Member must satisfy enum value set: [ALLOW, ALLOW_SPECIFIC_REPOSITORIES, BLOCK, INHERIT]"
   divergence_key: service=codeartifact|UpdatePackageGroupOriginConfiguration|status=400->400|keys=$.message

('rev one', 'ipv6' and the PUBLISH=DENY entry are the rejected values from each request; they fill the message template and are not part of it.)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay codeartifact-asset-read-revision-whitespace-pattern step task#5 - GetPackageVersionAsset with a 'revision' containing a space - and read $.message: the pattern printed is \S+ instead of [^\p{C}\p{IsWhitespace}]+.
3. Cause 2: replay codeartifact-repository-endpoint-type-enum step task#4 - GetRepositoryEndpoint with endpointType outside the enum - and read the bracketed value set order.
4. Cause 3: replay codeartifact-package-group-origin-restriction-mode-enum step task#3 - UpdatePackageGroupOriginConfiguration with a restrictions entry whose value is outside PackageGroupOriginRestrictionMode - and compare the member path and the nested 'Map value must satisfy constraint' wrapper against the recording.
