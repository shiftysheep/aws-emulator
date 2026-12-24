Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-delete-package-versions-expected-status-enum
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-delete-package-versions-expected-status-enum codeartifact-dispose-versions-revision-value-length-bound copy-package-versions-revision-length-bound
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|DeletePackageVersions|2xx->2xx|$.failedVersions.3.1.4.errorMessage
Issue-Key: codeartifact|DisposePackageVersions|2xx->2xx|$.failedVersions.2.1.0.errorMessage
Issue-Key: codeartifact|CopyPackageVersions|2xx->2xx|$.failedVersions.2.1.0.errorMessage
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact batch version operations still emit an emulator-authored failedVersions errorMessage on three more steps

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePackageVersions

## Description
The batch package-version operations answer 200 with a per-version outcome map, and for every per-version failure the emulator fills the entry's errorMessage with a sentence of its own, where the recorded AWS response resolves no value at that path. Three causes, on three fixture steps and one operation (DeletePackageVersions) that the existing open issue does not reach; each has to be re-replayed.

Cause 1 of 3: DeletePackageVersions, a version that is absent or not in the expected status.
AWS: Smithy DeletePackageVersions http 200, output member 'failedVersions' targets PackageVersionErrorMap (key PackageVersion, value PackageVersionError); PackageVersionError has exactly two OPTIONAL members, 'errorCode' (PackageVersionErrorCode: ALREADY_EXISTS | MISMATCHED_REVISION | MISMATCHED_STATUS | NOT_ALLOWED | NOT_FOUND | SKIPPED) and 'errorMessage'. The model does not state the text AWS puts in errorMessage, so this is recorded behavior only: in the recording the failing version appears under failedVersions keyed by its version string with its errorCode, and the comparator resolves NO value at $.failedVersions.<version>.errorMessage on the expected side (the key contains dots, which is why the diff path reads as it does).
Emulator: the handler always populates errorMessage with its own sentence for the chosen errorCode, so the 200 body carries prose no real CodeArtifact response contains.
Why: a client that surfaces, logs or branches on failedVersions[version].errorMessage reads emulator-authored text; code written against the emulator mis-renders or mis-branches against AWS, and a client that treats the member's presence as significant behaves differently.
Fix: the per-version error construction (the version_error() helper) of the DeletePackageVersions handler in the codeartifact crate - it must report the per-version failure by errorCode and leave errorMessage as the recording has it.
Traces: codeartifact-delete-package-versions-expected-status-enum#task#6 (version 3.1.4).

Cause 2 of 3: DisposePackageVersions, a version whose pinned revision does not match.
AWS: as cause 1 (DisposePackageVersions http 200, failedVersions -> PackageVersionErrorMap); recorded behavior only - no value at $.failedVersions.<version>.errorMessage.
Emulator: emits its own errorMessage sentence in the entry.
Why: as cause 1, on the dispose path.
Fix: the version_error() helper of the DisposePackageVersions handler.
Traces: codeartifact-dispose-versions-revision-value-length-bound#task#6 (version 2.1.0).

Cause 3 of 3: CopyPackageVersions, a version whose pinned revision does not match.
AWS: as cause 1 (CopyPackageVersions http 200, failedVersions -> PackageVersionErrorMap); recorded behavior only.
Emulator: emits its own errorMessage sentence in the entry.
Why: as cause 1, on the copy path.
Fix: the version_error() helper of the CopyPackageVersions handler.
Traces: copy-package-versions-revision-length-bound#task#5 (version 2.1.0).

The open issue 20261108T214908Z-codeartifact-batch-package-version-operations-report-a-failedversions.md describes the same defect but carries the replay keys for CopyPackageVersions/UpdatePackageVersionsStatus/DisposePackageVersions on other fixture steps only, and does NOT cover DeletePackageVersions at all; the replay marked none of these three steps owned. Open issue 20261216T202848Z-codeartifact-events-batch-package-version-writes-ignore-per.md concerns per-version preconditions on the event path, not this member.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Status 200 on both sides in all three causes; only the failedVersions entry diverges.

1) DeletePackageVersions - fixture codeartifact-delete-package-versions-expected-status-enum, step task#6:
   $.failedVersions.3.1.4.errorMessage: value_mismatch (expected None, got None)
   divergence_key: service=codeartifact|DeletePackageVersions|status=200->200|keys=$.failedVersions.3.1.4.errorMessage

2) DisposePackageVersions - fixture codeartifact-dispose-versions-revision-value-length-bound, step task#6:
   $.failedVersions.2.1.0.errorMessage: value_mismatch (expected None, got None)
   divergence_key: service=codeartifact|DisposePackageVersions|status=200->200|keys=$.failedVersions.2.1.0.errorMessage

3) CopyPackageVersions - fixture copy-package-versions-revision-length-bound, step task#5:
   $.failedVersions.2.1.0.errorMessage: value_mismatch (expected None, got None)
   divergence_key: service=codeartifact|CopyPackageVersions|status=200->200|keys=$.failedVersions.2.1.0.errorMessage

Expected (AWS recording): the failing version appears under failedVersions with its errorCode and no errorMessage value at that path.
Actual (emulator): the entry carries an errorMessage the emulator composed. (3.1.4 and 2.1.0 are the version keys of those particular requests; they are not part of the requirement.)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay codeartifact-delete-package-versions-expected-status-enum step task#6: DeletePackageVersions naming a version that is not in the expected status, and read $.failedVersions.<version> of the 200 response - it carries an errorMessage the recording does not.
3. Repeat with codeartifact-dispose-versions-revision-value-length-bound#task#6 (DisposePackageVersions) and copy-package-versions-revision-length-bound#task#5 (CopyPackageVersions).
4. Compare each failedVersions entry member by member against the recorded response.
