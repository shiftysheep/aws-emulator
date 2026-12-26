Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-description-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-description-length-bound cloudextensions-profile-entry-grammar-and-tag-limits cloudextensions-profile-entry-lifecycle cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|UpdateProfile|2xx->2xx|$.createdAt
Issue-Key: cloudextensions|UpdateProfile|2xx->2xx|$.extensionDefaults
Issue-Key: cloudextensions|UpdateProfile|2xx->2xx|$.updatedAt
Issue-Related: 20261217T125705Z-cloudextensions-profile-entry-projection-serves-catalog-defaults-instead-of.md
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Entry and profile update responses emit epoch-number timestamps and drop extensionDefaults

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfile

## Description
The write and read paths for profiles and profile entries that the already-filed timestamp issue does not cover emit their modelled date-time members as bare JSON numbers, and UpdateProfile additionally loses the profile's extensionDefaults. Five causes, all on cloudextensions, all with a matching HTTP status. Related open issues, which cover DIFFERENT operations and do NOT carry these replay keys: 20261216T193856Z-cloudextensions-profile-and-extension-timestamps-serialized-as-epoch-numbers.md (CreateProfile/GetProfile/ListProfiles/ListExtensions) and 20261216T193856Z-cloudextensions-createprofile-drops-extensiondefaults-and-description-from-stored-profile.md (CreateProfile).

Cause 1 of 5: UpdateProfile response timestamps.
AWS: Smithy UpdateProfileOutput.createdAt and .updatedAt target IsoTimestamp, @required, @timestampFormat("date-time"); the service's only protocol is restJson1, so a date-time member is serialized as an RFC3339/ISO-8601 string, never as a number.
Emulator: both members are JSON numbers (epoch seconds with a fractional part) in the 200 body.
Why: a generated client fails to deserialize the update response, or a lenient one hands the caller a wrong instant; the caller cannot tell when the profile was last modified.
Fix: the restJson1 response serializer for this service's IsoTimestamp members, on the UpdateProfile projection.
Traces: cloudextensions-profile-description-length-bound#task#2 (cluster also covers that fixture's task#6 and cloudextensions-profile-entry-grammar-and-tag-limits#task#12).

Cause 2 of 5: UpdateProfile drops the profile's extensionDefaults.
AWS: UpdateProfileInput.extensionDefaults and UpdateProfileOutput.extensionDefaults both target ExtensionDefaults {executionRole: ClearableRoleArn, interfaceDefaults: InterfaceDefaults}, documented as "Default runtime settings for the profile entries in this profile"; a profile that carries extension defaults reports them back on every update, since only an explicit clear removes them.
Emulator: $.extensionDefaults is absent from the 200 UpdateProfile body even though the profile was created with interfaceDefaults set.
Why: the defaults that every entry in the profile inherits become invisible, so a client cannot confirm or reconcile them; combined with the create-side loss this means the member is never observable.
Fix: the profile state record and the UpdateProfile projection must persist and emit extensionDefaults rather than omitting it.
Traces: cloudextensions-profile-description-length-bound#task#2 (same step as cause 1).

Cause 3 of 5: CreateProfileEntry response timestamps.
AWS: CreateProfileEntryOutput.createdAt / .updatedAt - IsoTimestamp, @required, @timestampFormat("date-time"); restJson1 serializes them as date-time strings.
Emulator: both are JSON numbers in the 201 body.
Why: the create of an entry cannot be deserialized by a generated client.
Fix: same serializer path as cause 1, on the profile-entry projection.
Traces: cloudextensions-profile-entry-lifecycle#task#2.

Cause 4 of 5: GetProfileEntry response timestamps.
AWS: GetProfileEntryOutput.createdAt / .updatedAt - same traits.
Emulator: both are JSON numbers in the 200 body.
Why: the primary read of an entry fails the same way, so neither path of the entry lifecycle is usable.
Fix: same serializer path, exercised through the entry read projection.
Traces: cloudextensions-profile-entry-lifecycle#task#4.

Cause 5 of 5: UpdateProfile timestamps on the pinned-release fixture.
AWS: as cause 1.
Emulator: numeric createdAt and updatedAt (updatedAt distinct from createdAt, so the instants are tracked - only their wire form is wrong).
Why: as cause 1.
Fix: as cause 1.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#2 (cluster also covers that fixture's task#4 and task#7).

## Evidence
Replay of trace set simparity-wire-aws-v1, 4 divergence clusters, verdict=mismatch, status matched in all four:
- cloudextensions-profile-description-length-bound#task#2 UpdateProfile 200: $.createdAt and $.updatedAt value_mismatch (expected a date-time shape, got 1797512000.87 / 1797512000.887); $.extensionDefaults missing (expected {'interfaceDefaults': {'http': {'authentication': {'runtimeCredentials': {}}}}}), affected_count 3 (also task#6 and cloudextensions-profile-entry-grammar-and-tag-limits#task#12).
- cloudextensions-profile-entry-lifecycle#task#2 CreateProfileEntry 201: $.createdAt / $.updatedAt numeric (1797511997.296).
- cloudextensions-profile-entry-lifecycle#task#4 GetProfileEntry 200: $.createdAt / $.updatedAt numeric (1797511997.296).
- cloudextensions-profile-update-and-pinned-extension-release#task#2 UpdateProfile 200: $.createdAt / $.updatedAt numeric, affected_count 3 (also task#4, task#7).
Smithy (services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json): UpdateProfileOutput.createdAt/updatedAt and CreateProfileEntryOutput/GetProfileEntryOutput.createdAt/updatedAt are IsoTimestamp @required @timestampFormat("date-time"); UpdateProfileOutput.extensionDefaults targets ExtensionDefaults{executionRole: ClearableRoleArn, interfaceDefaults}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /profiles with extensionDefaults.interfaceDefaults set, then PATCH /profiles/{identifier} - the 200 body's createdAt/updatedAt are JSON numbers rather than ISO-8601 strings and extensionDefaults is absent.
3. POST /profiles/{profileIdentifier}/entries - the 201 body's createdAt/updatedAt are JSON numbers.
4. GET /profiles/{profileIdentifier}/entries/{identifier} - same numeric timestamps on the read path.
