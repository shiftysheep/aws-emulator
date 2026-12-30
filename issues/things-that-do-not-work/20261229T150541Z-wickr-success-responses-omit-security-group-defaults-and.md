Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-delete-bot-unknown-and-created-ids
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-delete-bot-unknown-and-created-ids wickr-security-group-rename-and-member-listing wickr-network-tag-untag-round-trip
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|ListSecurityGroups|2xx->2xx|$.securityGroups[*]
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.id
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.activeDirectoryOutOfSync
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.allowCombinedDashboard
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.alwaysReauthenticate
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.atakPackageValues
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.awsNetworkType
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.calling
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canAddContact
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canChangePassword
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canCreateRoom
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canStartCall
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.certificatePinningEnabled
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.checkForUpdates
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.chimeLauncherIntegEnabled
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableAtak
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableBotButtonsInRooms
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableClientMetrics
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableCrashReports
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableGuestFederation
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableMlsProtocol
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableNotificationPreview
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableOpenAccessOption
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableRestrictedGlobalFederation
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableRichProfileCard
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableTrustedDataFormat
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.federationMode
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.filesEnabled
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.forceDeviceLockout
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.forceOpenAccess
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.forceReadReceipts
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.friendFinder
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.globalFederation
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.inviteUser
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.isLinkPreviewEnabled
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.legacyDownload
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.locationAllowMaps
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.locationEnabled
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.lockoutThreshold
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxAutoDownloadSize
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxBor
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxNonSsoSessionMinutes
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxTtl
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxUploadSize
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.messageForwardingEnabled
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.onlyShowInNetwork
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.passwordRequirements
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.permittedNetworks
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.permittedWickrAwsNetworks
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.permittedWickrEnterpriseNetworks
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.presenceEnabled
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.quickResponses
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.readReceiptConfig
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.showMasterRecoveryKey
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.shredder
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.ssoMaxIdleMinutes
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.trustedDataFormat
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.useDirectorySearch
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.useHostedFederatedCalls
Issue-Key: wickr|CreateSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.verificationMode
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.name
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.activeDirectoryOutOfSync
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.allowCombinedDashboard
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.alwaysReauthenticate
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.atakPackageValues
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.awsNetworkType
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.calling
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canAddContact
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canChangePassword
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canCreateRoom
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.canStartCall
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.certificatePinningEnabled
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.checkForUpdates
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.chimeLauncherIntegEnabled
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableAtak
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableBotButtonsInRooms
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableClientMetrics
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableCrashReports
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableGuestFederation
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableMlsProtocol
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableNotificationPreview
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableOpenAccessOption
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableRestrictedGlobalFederation
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableRichProfileCard
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.enableTrustedDataFormat
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.federationMode
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.filesEnabled
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.forceDeviceLockout
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.forceOpenAccess
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.forceReadReceipts
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.friendFinder
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.globalFederation
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.inviteUser
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.isLinkPreviewEnabled
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.legacyDownload
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.locationAllowMaps
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.locationEnabled
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.lockoutThreshold
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxAutoDownloadSize
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxBor
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxNonSsoSessionMinutes
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxTtl
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.maxUploadSize
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.messageForwardingEnabled
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.onlyShowInNetwork
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.passwordRequirements
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.permittedNetworks
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.permittedWickrAwsNetworks
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.permittedWickrEnterpriseNetworks
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.presenceEnabled
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.quickResponses
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.readReceiptConfig
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.showMasterRecoveryKey
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.shredder
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.ssoMaxIdleMinutes
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.trustedDataFormat
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.useDirectorySearch
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.useHostedFederatedCalls
Issue-Key: wickr|GetSecurityGroup|2xx->2xx|$.securityGroup.securityGroupSettings.verificationMode
Issue-Key: wickr|TagResource|2xx->2xx|$
Issue-Key: wickr|TagResource|2xx->2xx|status
Issue-Key: wickr|UntagResource|2xx->2xx|$
Issue-Key: wickr|UntagResource|2xx->2xx|status
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 18be1bd45226ffc1234c0651c33b2683fba1ab31

# wickr success responses omit security-group defaults and answer 200 where AWS answers 204

> _Note: this issue was identified against the code base at commit `18be1bd45226ffc1234c0651c33b2683fba1ab31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSecurityGroups

## Description
Five net-new root causes in the Wickr Admin API emulator, all from this wire corpus replay, all in what a SUCCESSFUL response carries. They are independent and each must be closed on its own. Related but NOT covering them: the open behavioral issue 20261229T135829Z-wickr-network-settings-and-security-group-projections-diverge (its Cause 5 is the same missing-securityGroupSettings-defaults fault seen from the behavioral suite; Causes 2 and 3 here are the wire evidence for it and name the exact members the recordings require), and the open stub issue 20261229T135829Z-wickr-updatesecuritygroup-stub (the unimplemented UpdateSecurityGroup, which is why the renamed group in Cause 3 still reads its old name — that part is ALREADY FILED and is not a cause here).

Cause 1 of 5: ListSecurityGroups reports no security groups for a network that must already own its default group.
AWS: Smithy models ListSecurityGroups output as securityGroups: SecurityGroupList of SecurityGroup, whose members id, name, isDefault, activeMembers, botMembers, modified and securityGroupSettings are all @required, and SecurityGroup$isDefault documents "whether this is the default security group for the network. Each network has only one default group." Recorded behavior: listing the groups of a freshly created network returns exactly one entry — isDefault true, name 'default' (lower case), activeMembers 0, botMembers 0, a shaped id and modified, and a FULLY POPULATED securityGroupSettings (the whole default policy: calling{...}, passwordRequirements{...}, shredder{...}, readReceiptConfig{...}, trustedDataFormat{...}, awsNetworkType 'legacy', maxTtl 7776000, maxUploadSize 1073741824, maxAutoDownloadSize 7340032, forceDeviceLockout 9, and the boolean capability set).
Emulator: the listing answered HTTP 200 with no entry at index 0 at all — an empty securityGroups list where the default group is required. CreateNetwork does seed a default record (src/ops/create_network.rs lines 245-271, DEFAULT_SECURITY_GROUP_ID "0") and the listing reads it through Store::security_groups_of/security_group_view (src/state.rs ~811 and ~842), so the seeded group is not reaching this listing for the network under test. Hypothesis: the network the listing is issued for is not the one whose group map was seeded (the group map is keyed separately from networks and is populated only on the CreateNetwork path), so the lookup falls through security_groups_of's unwrap_or_default() to an empty vector. Separately and in the same cause: even when the seeded group IS reported, its name is 'Default' (crate::state::DEFAULT_SECURITY_GROUP_NAME) where the recording carries 'default'.
Why: every flow that needs a group id — creating a user or a bot, assigning membership, reading the network's effective policy — starts by listing the network's groups. An empty listing makes a brand-new network unusable and makes 'the default group' unfindable; a client that indexes securityGroups[0] fails outright.
Fix: the security-group listing path and the default-group seeding it reads — Store::security_groups_of / security_group_view in services/service-com-amazonaws-wickr-wickradminapi/src/state.rs and the seeding in src/ops/create_network.rs, which must guarantee every live network reports its default group (named 'default') with the full default settings projection of Cause 2.
Traces: wickr-delete-bot-unknown-and-created-ids#setup#2 (ListSecurityGroups, $.securityGroups[0] missing).

Cause 2 of 5: CreateSecurityGroup returns a group with an empty securityGroupSettings and a counter id.
AWS: Smithy marks CreateSecurityGroup output securityGroup @required and SecurityGroup$securityGroupSettings @required; SecurityGroupSettingsRequest is "a subset of SecurityGroupSettings containing only the modifiable federation and security settings". Recorded behavior: the created group comes back already carrying the service's whole default policy for every setting the request did not name — allowCombinedDashboard true, alwaysReauthenticate false, atakPackageValues [], awsNetworkType 'legacy', calling{canAddtoCall/canStart11Call/canStartGroupCall/canStartRoomCall/canStartScreenShare/canVideoCall true, forceTcpCall false}, canAddContact/canChangePassword/canCreateRoom/canStartCall/checkForUpdates true, chimeLauncherIntegEnabled 0, the enable* flags, filesEnabled true, forceDeviceLockout 9, forceReadReceipts true, friendFinder true, globalFederation true, inviteUser 2, maxAutoDownloadSize 7340032, maxBor 0, maxTtl 7776000, maxUploadSize 1073741824, passwordRequirements{minLength 8, regex '^.{8,}', ...}, presenceEnabled true, quickResponses [], readReceiptConfig{status 0, timestamp 0}, shredder{...}, trustedDataFormat{provider 'virtru', url ''}, federationMode, lockoutThreshold, verificationMode and the rest — plus an id whose shape the recorded ids share.
Emulator: crate::state::requested_security_group_settings (src/state.rs ~594) copies only the members the request named and fills the rest from Default (all None), so the response's securityGroupSettings has every one of those ~60 members absent; and the id is '1', the first value of the per-network counter FIRST_SECURITY_GROUP_ID (src/state.rs ~581), which does not match the shape of the ids the recording carries. Hypothesis for the id: AWS issues security-group ids from a wider id space than a 1-based per-network counter.
Why: a client cannot read the effective policy of a group it just created — read-modify-write of one setting fails on a missing key, drift detection sees every setting as unset, and policy assertions on e.g. forceDeviceLockout or passwordRequirements have nothing to read. A one-character id also collides with the shape clients persist and echo back.
Fix: the security-group state and its creation path — crate::state::requested_security_group_settings and SecurityGroupRecord seeding in src/state.rs (used by src/ops/create_security_group.rs) must materialize the service's default settings and overlay only what the request named, and the group-id minting must produce ids of the recorded shape.
Traces: wickr-security-group-rename-and-member-listing#setup#2 (CreateSecurityGroup, $.securityGroup.id '1' and ~60 missing securityGroupSettings members).

Cause 3 of 5: GetSecurityGroup reports the same empty securityGroupSettings on a read.
AWS: as above — SecurityGroup$securityGroupSettings is @required and documented as "the comprehensive configuration settings that define capabilities and restrictions for members of this security group". Recorded behavior: a read of an existing group reports the full settings document, the same projection CreateSecurityGroup answers with.
Emulator: the read answered 200 with securityGroupSettings carrying none of those members (allowCombinedDashboard, alwaysReauthenticate, atakPackageValues, awsNetworkType, calling, canAddContact, ... all absent), because the read projects the same under-populated record Cause 2 stores. This is the READ side of the projection and must be closed with it: whatever fills the record on create has to be reported here unchanged. (The step also shows $.securityGroup.name still holding the pre-rename name; that is the ALREADY FILED UpdateSecurityGroup stub, not part of this cause.)
Why: a client reading a group's policy — to display it, to diff it, or to compute a legal next value for a threshold — gets an empty document and cannot proceed.
Fix: the shared security-group projection Store::security_group_view in src/state.rs together with the record it reads (Cause 2), so every operation reporting a group reports the full settings document.
Traces: wickr-security-group-rename-and-member-listing#task#4 (GetSecurityGroup, missing securityGroupSettings members).

Cause 4 of 5: TagResource answers 200 with a body where AWS answers 204 with none.
AWS: Smithy gives TagResource output shape Unit (no members) — it returns nothing. Recorded behavior: the write is acknowledged with HTTP 204 and an empty body — no entity at all, and so no entity headers either.
Emulator: the step answered HTTP 200 and the response carried an ETag entry ('"e3b0c44298fc1c149afbf4c8996fb924"' in this run — the digest of the empty body; the value is per-run, the defect is that an entity/ETag is produced at all) where the recording has an empty document. src/ops/tag_resource.rs pins the status explicitly: `const SUCCESS_STATUS: u16 = 200u16` and TagResourceOutput::SCHEMA's with_http(..., Some(200u16)) — the file's own comment notes that removing the binding makes "a modelled 204 answer 200", which is exactly what happens here.
Why: clients and HTTP middleware distinguish 204 from 200 — a 200 promises an entity, so proxies, caches and SDK response handlers will try to read and validate a body (and an ETag invites conditional-request handling) for a call that returns nothing.
Fix: TagResource's success status and response serialization — SUCCESS_STATUS and the output schema's @http code in services/service-com-amazonaws-wickr-wickradminapi/src/ops/tag_resource.rs must be 204 with no body and no entity headers.
Traces: wickr-network-tag-untag-round-trip#task#4 (TagResource, expected 204 {}, got 200 with an ETag entry).

Cause 5 of 5: UntagResource answers 200 with a body where AWS answers 204 with none.
AWS: Smithy gives UntagResource output shape Unit as well. Recorded behavior: HTTP 204 with an empty body.
Emulator: HTTP 200 with the same ETag-of-the-empty-body entry, from the same pinned 200 success status in src/ops/untag_resource.rs. It is a separate operation with its own status binding, so it is a separate cause from Cause 4 even though the correction is identical.
Why: same as Cause 4 — a tag removal that reports 200-with-entity is handled as a content response by middleware and SDK deserializers that expect no content.
Fix: UntagResource's success status and response serialization — SUCCESS_STATUS and the output schema's @http code in src/ops/untag_resource.rs must be 204 with no body and no entity headers.
Traces: wickr-network-tag-untag-round-trip#task#6 (UntagResource, expected 204 {}, got 200 with an ETag entry).

## Evidence
All evidence is from the simparity-wire-aws-v1 replay of this checkout (125 steps, 81 passed, 42 mismatched, 11 divergence clusters — all wickr, none carrying stub_path or owned_by).

Cause 1 — wickr-delete-bot-unknown-and-created-ids#setup#2, ListSecurityGroups, verdict mismatch, divergence_key service=wickr|ListSecurityGroups|status=200->200|keys=$.securityGroups[0]:
  Expected: securityGroups[0] == {id: <shaped>, activeDirectoryGuid: null, isDefault: true, name: 'default', activeMembers: 0, botMembers: 0, modified: <shaped>, securityGroupSettings: {allowCombinedDashboard: true, alwaysReauthenticate: false, atakPackageValues: [], awsNetworkType: 'legacy', calling: {...}, canAddContact: true, ..., forceDeviceLockout: 9, maxAutoDownloadSize: 7340032, maxTtl: 7776000, maxUploadSize: 1073741824, passwordRequirements: {minLength: 8, regex: '^.{8,}', ...}, readReceiptConfig: {status: 0, timestamp: 0}, shredder: {...}, trustedDataFormat: {provider: 'virtru', url: ''}, ...}}.
  Actual:   HTTP 200 with securityGroups[0] missing (empty listing).
  Source: src/ops/create_network.rs:245-271 (default group seeding, DEFAULT_SECURITY_GROUP_ID "0", DEFAULT_SECURITY_GROUP_NAME "Default"), src/state.rs ~811 security_groups_of (unwrap_or_default), ~842 security_group_view.

Cause 2 — wickr-security-group-rename-and-member-listing#setup#2, CreateSecurityGroup, divergence_key service=wickr|CreateSecurityGroup|status=200->200|keys=$.securityGroup.id,$.securityGroup.securityGroupSettings.* (~60 members):
  Expected: a shaped $.securityGroup.id and a fully populated securityGroupSettings.
  Actual:   $.securityGroup.id == '1'; allowCombinedDashboard, alwaysReauthenticate, atakPackageValues, awsNetworkType, calling, canAddContact, canChangePassword, canCreateRoom, canStartCall, certificatePinningEnabled, checkForUpdates, chimeLauncherIntegEnabled, enableAtak, enableBotButtonsInRooms, enableClientMetrics, enableCrashReports, enableGuestFederation, enableMlsProtocol, enableNotificationPreview, enableOpenAccessOption, enableRestrictedGlobalFederation, enableRichProfileCard, enableTrustedDataFormat, federationMode, filesEnabled, forceDeviceLockout, forceOpenAccess, forceReadReceipts, friendFinder, globalFederation, inviteUser, isLinkPreviewEnabled, legacyDownload, locationAllowMaps, locationEnabled, lockoutThreshold, maxAutoDownloadSize, maxBor, maxNonSsoSessionMinutes, maxTtl, maxUploadSize, messageForwardingEnabled, onlyShowInNetwork, passwordRequirements, permittedNetworks, permittedWickrAwsNetworks, permittedWickrEnterpriseNetworks, presenceEnabled, quickResponses, readReceiptConfig, showMasterRecoveryKey, shredder, ssoMaxIdleMinutes, trustedDataFormat, useDirectorySearch, useHostedFederatedCalls, verificationMode, activeDirectoryOutOfSync — all None.
  Source: src/state.rs ~594 requested_security_group_settings (copies only requested members, `..Default::default()`), ~581 FIRST_SECURITY_GROUP_ID = 1.

Cause 3 — wickr-security-group-rename-and-member-listing#task#4, GetSecurityGroup, divergence_key service=wickr|GetSecurityGroup|status=200->200|keys=$.securityGroup.name,$.securityGroup.securityGroupSettings.*:
  Expected: the full securityGroupSettings document on a read.
  Actual:   the same ~60 absent members. ($.securityGroup.name also still reads the pre-rename name — the already-filed UpdateSecurityGroup stub.)

Cause 4 — wickr-network-tag-untag-round-trip#task#4, TagResource, divergence_key service=wickr|TagResource|status=204->200|keys=$,status:
  Expected: HTTP 204, body {}.
  Actual:   HTTP 200, body carrying {'ETag': '"e3b0c44298fc1c149afbf4c8996fb924"'} (the ETag value is this run's digest of the empty body; the requirement is 204 with no entity).
  Source: src/ops/tag_resource.rs lines 99-110 (with_http(..., Some(200u16))) and line 180 (const SUCCESS_STATUS: u16 = 200u16).

Cause 5 — wickr-network-tag-untag-round-trip#task#6, UntagResource, divergence_key service=wickr|UntagResource|status=204->200|keys=$,status:
  Expected: HTTP 204, body {}.
  Actual:   HTTP 200 with the same ETag entry.
  Source: src/ops/untag_resource.rs, the same pinned 200 success status and output @http code.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus). Per cause, against the Wickr Admin API endpoint:

Cause 1: POST /networks (CreateNetwork) then GET /networks/{networkId}/security-groups. Emulator: 200 with an empty securityGroups list. AWS: one entry, isDefault true, name 'default', with the full default securityGroupSettings. (Fixture wickr-delete-bot-unknown-and-created-ids, setup#2.)
Cause 2: POST /networks/{networkId}/security-groups with name=<n> and securityGroupSettings naming at most a couple of members. Emulator: securityGroup.id '1' and securityGroupSettings with every unnamed member absent. AWS: a shaped id and the complete default policy. (Fixture wickr-security-group-rename-and-member-listing, setup#2.)
Cause 3: GET /networks/{networkId}/security-groups/{groupId} for that group. Emulator: the same empty securityGroupSettings. AWS: the full document. (Same fixture, task#4.)
Cause 4: POST /tags/{networkArn} with a tag map. Emulator: 200 with an ETag-bearing entity. AWS: 204 with no body. (Fixture wickr-network-tag-untag-round-trip, task#4.)
Cause 5: DELETE /tags/{networkArn}?tagKeys=<key>. Emulator: 200 with an ETag-bearing entity. AWS: 204 with no body. (Same fixture, task#6.)
