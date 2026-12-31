Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-entry-execution-role-grammar
Issue-Step: setup#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-entry-execution-role-grammar cloudextensions-profile-entry-grammar-and-tag-limits cloudextensions-profile-entry-tags-and-settings-update cloudextensions-profile-update-and-pinned-extension-release
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.approvedCapabilities.parameterStoreRead.aws.services.ssm[*]
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.createdAt
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.latestVersion
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.resolvedVersion
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.updatedAt
Issue-Key: cloudextensions|CreateProfileEntry|2xx->2xx|$.versionPolicy
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.approvedCapabilities.parameterStoreRead.aws.services.ssm[*]
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.createdAt
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.latestVersion
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.resolvedVersion
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.updatedAt
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.versionPolicy
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.executionRole
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.description
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.effectiveSettings.ttlSeconds
Issue-Key: cloudextensions|GetProfileEntry|2xx->2xx|$.effectiveSettings.maxCacheEntries
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Profile entry projection serves catalog defaults instead of stored entry state

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProfileEntry

## Description
Every ProfileEntry body this service returns is built from the extension catalog's defaults rather than from the entry that was stored: the version policy the caller set is dropped and the version members report the catalog's newest release instead of the selector-matched one, the approved AWS capability list differs from the capability set the catalog publishes, and members written by UpdateProfileEntry (executionRole, description, settings) are not reflected in the projection at all. Nine causes, all on cloudextensions, all with a matching HTTP status and a diverging body.

Cause 1 of 9: CreateProfileEntry drops versionPolicy and ignores the version selector.
AWS: Smithy CreateProfileEntryOutput.versionPolicy targets VersionPolicy {updateStrategy: UpdateStrategy enum AUTOMATIC|MANUAL, versionSelector: SemanticVersionSelector pattern ^(0|[1-9]\d{0,7})(\.[xX*](\.[xX*])?|\.(0|[1-9]\d{0,7})(\.([xX*]|0|[1-9]\d{0,7}))?)?$}, documented as "An optional version selector that constrains which versions are eligible"; resolvedVersion and latestVersion target SemanticVersion. A create that supplies a versionPolicy is echoed that policy back, and resolvedVersion is the catalog version the selector admits, not simply the newest one. Recorded behavior for the catalog itself: the recording's catalog publishes the selector-matched version for this extension and grants the ssm operation set GetParameter/GetParameters for the parameterStoreRead capability.
Emulator: returns NO versionPolicy member at all, and reports resolvedVersion = latestVersion = the catalog's newest release (2.1.0 against a recorded 1.0.0 selected by versionSelector '1.x.x'); $.approvedCapabilities.parameterStoreRead.aws.services.ssm[1] is 'GetParametersByPath' where the recording grants 'GetParameters'. (createdAt/updatedAt are also numeric here; that serializer fault is filed separately.)
Why: a client that pins an entry to a minor version is told the entry resolved to a version it explicitly excluded, and cannot read back the policy it just set - so pinning is silently unobservable and an automation that re-asserts the policy loops. The capability list misreports which AWS API calls the entry is allowed to make.
Fix: the profile-entry projection and the extension catalog data in the service's state module - the stored versionPolicy must be echoed, resolvedVersion computed from the selector, and the catalog's published aws.services operation lists must match the catalog the service publishes.
Traces: cloudextensions-profile-entry-execution-role-grammar#setup#3.

Cause 2 of 9: GetProfileEntry repeats the same projection on read.
AWS: GetProfileEntryOutput carries the same versionPolicy / resolvedVersion / latestVersion / approvedCapabilities members as the create output.
Emulator: versionPolicy missing, resolvedVersion and latestVersion both the catalog's newest release, ssm[1] 'GetParametersByPath'.
Why: the read-back path a caller uses to confirm a create is wrong in the same way, so the divergence cannot be detected or corrected by re-reading.
Fix: same projection as cause 1 (read and create share it).
Traces: cloudextensions-profile-entry-execution-role-grammar#task#5 (cluster also covers that fixture's task#9).

Cause 3 of 9: an executionRole set on the entry is absent from the read-back.
AWS: ProfileEntry output member executionRole targets RoleArn (length 20..1011, pattern ^arn:[a-z0-9-]+:iam:[a-z0-9-]*:[0-9]{0,12}:role/[a-zA-Z0-9/_+=,.@-]+$); UpdateProfileEntry accepts ClearableRoleArn, where only the EMPTY string clears the role, so a valid role ARN is stored and returned on every later read.
Emulator: after an UpdateProfileEntry that sets a valid role ARN, $.executionRole is missing from the GetProfileEntry body (alongside the cause-1 members).
Why: a caller cannot tell which IAM role the entry will assume; a client that reconciles desired against actual state sees the role as unset and rewrites it forever.
Fix: the UpdateProfileEntry state mutation and the projection's executionRole member - an empty string clears, a present ARN persists.
Traces: cloudextensions-profile-entry-execution-role-grammar#task#7.

Cause 4 of 9: CreateProfileEntry capability list and latestVersion on a second fixture.
AWS: as cause 1 - approvedCapabilities is a map of CapabilityPath to CapabilityDefinition (union; the aws member is AwsServiceCapability {services: map of service name to the operation list the extension may invoke}), and latestVersion is the catalog's published release for the extension.
Emulator: ssm[1] = 'GetParametersByPath' instead of 'GetParameters', and latestVersion reports 2.1.0 where the recording reports the catalog's released version.
Why: as cause 1.
Fix: as cause 1 (catalog data).
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#9 (cluster also covers cloudextensions-profile-entry-tags-and-settings-update#setup#2).

Cause 5 of 9: GetProfileEntry read-back of cause 4.
AWS: as cause 2.
Emulator: same ssm[1] and latestVersion divergence on the read path.
Fix: as cause 1.
Traces: cloudextensions-profile-entry-grammar-and-tag-limits#task#10.

Cause 6 of 9: UpdateProfileEntry's description and settings never reach the entry.
AWS: UpdateProfileEntry accepts description (ClearableDescription_256, only the empty string clears) and settings (Settings document); the entry's effectiveSettings is the extension's defaults overlaid with the entry's own settings, so a settings update changes the effective value, and the description persists.
Emulator: after an update that sets a description and a settings value, GetProfileEntry returns NO description member and reports effectiveSettings.ttlSeconds as the extension default (120) rather than the value the update supplied (3600); updatedAt is unchanged from createdAt, so the write is not recorded at all.
Why: the update reports success but changes nothing observable - a client configuring an extension's runtime behavior believes the setting took effect while the entry still runs on defaults.
Fix: the UpdateProfileEntry handler's state mutation (store description and merge settings, and bump updatedAt) plus the effectiveSettings overlay in the projection.
Traces: cloudextensions-profile-entry-tags-and-settings-update#task#11.

Cause 7 of 9: a second settings update is likewise discarded.
AWS: as cause 6; a later settings update overlays further keys (maxCacheEntries) on top of the previously stored ones.
Emulator: effectiveSettings.maxCacheEntries is the extension default (3000) instead of the updated value (4000) and ttlSeconds is still 120; description still missing.
Why: as cause 6 - successive updates accumulate nothing.
Fix: as cause 6.
Traces: cloudextensions-profile-entry-tags-and-settings-update#task#14.

Cause 8 of 9: CreateProfileEntry capability list on the pinned-release fixture.
AWS: as cause 1.
Emulator: ssm[1] = 'GetParametersByPath' instead of 'GetParameters'.
Fix: as cause 1 (catalog data).
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#13.

Cause 9 of 9: GetProfileEntry read-back of cause 8.
AWS: as cause 2.
Emulator: same capability-list divergence on read.
Fix: as cause 1.
Traces: cloudextensions-profile-update-and-pinned-extension-release#task#14.

## Evidence
Replay of trace set simparity-wire-aws-v1, 9 divergence clusters, verdict=mismatch, expected and actual status equal in all nine (201 for create, 200 for read):
- cloudextensions-profile-entry-execution-role-grammar#setup#3 CreateProfileEntry 201: $.versionPolicy missing (expected {'updateStrategy': 'AUTOMATIC', 'versionSelector': '1.x.x'}); $.resolvedVersion and $.latestVersion expected '1.0.0', got '2.1.0'; $.approvedCapabilities.parameterStoreRead.aws.services.ssm[1] expected 'GetParameters', got 'GetParametersByPath'.
- cloudextensions-profile-entry-execution-role-grammar#task#5 GetProfileEntry 200: identical member set (affected_count 2, also task#9).
- cloudextensions-profile-entry-execution-role-grammar#task#7 GetProfileEntry 200: additionally $.executionRole missing (expected the role ARN the preceding UpdateProfileEntry set).
- cloudextensions-profile-entry-grammar-and-tag-limits#task#9 CreateProfileEntry 201: ssm[1] 'GetParametersByPath'; $.latestVersion '2.1.0' against a shaped recorded value (affected_count 2, also cloudextensions-profile-entry-tags-and-settings-update#setup#2).
- cloudextensions-profile-entry-grammar-and-tag-limits#task#10 GetProfileEntry 200: same two members.
- cloudextensions-profile-entry-tags-and-settings-update#task#11 GetProfileEntry 200: $.description missing (expected the description set by the update); $.effectiveSettings.ttlSeconds expected 3600, got 120; $.updatedAt equal to $.createdAt; ssm[1] 'GetParametersByPath'.
- cloudextensions-profile-entry-tags-and-settings-update#task#14 GetProfileEntry 200: $.effectiveSettings.maxCacheEntries expected 4000, got 3000; ttlSeconds expected 3600, got 120; $.description missing.
- cloudextensions-profile-update-and-pinned-extension-release#task#13 CreateProfileEntry 201: ssm[1] 'GetParametersByPath'.
- cloudextensions-profile-update-and-pinned-extension-release#task#14 GetProfileEntry 200: ssm[1] 'GetParametersByPath'.
Smithy (services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json): CreateProfileEntryOutput/GetProfileEntryOutput members versionPolicy (VersionPolicy{updateStrategy,versionSelector}), resolvedVersion/latestVersion (SemanticVersion), executionRole (RoleArn), description (Description_256), effectiveSettings (Settings document), approvedCapabilities (ApprovedCapabilities -> CapabilityDefinition union with aws: AwsServiceCapability{services}); UpdateProfileEntry input description/executionRole are the Clearable* variants whose empty string clears.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /profiles/{profileIdentifier}/entries for a catalog extension with versionPolicy {updateStrategy: AUTOMATIC, versionSelector: '1.x.x'} - the 201 body has no versionPolicy member and reports resolvedVersion/latestVersion as the catalog's newest release rather than the selector-matched one.
3. Read the same body's approvedCapabilities.parameterStoreRead.aws.services.ssm - the operation list contains GetParametersByPath where the published catalog grants GetParameters.
4. PATCH the entry with a valid executionRole, a description and a settings document, then GET /profiles/{profileIdentifier}/entries/{identifier} - executionRole and description are absent and effectiveSettings still reports the extension defaults, with updatedAt unchanged.
5. PATCH the entry a second time with another settings key - the read-back still reports the defaults.
