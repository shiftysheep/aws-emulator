Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-studio-user-profile-create-describe-delete
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-studio-user-profile-create-describe-delete sagemaker-studio-user-profile-listing-by-domain studio-domain-user-presigned-url-lifecycle user-profile-update-execution-role sagemaker-space-describe-list-delete sagemaker-space-settings-update
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.HomeEfsFileSystemUid
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings.AutoMountHomeEFS
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.Url
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: d0d0b6231289d0ce60478d60b70bb54fe3494b8d

# SageMaker Studio describes omit modeled members and announce a loopback URL

> _Note: this issue was identified against the code base at commit `d0d0b6231289d0ce60478d60b70bb54fe3494b8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUserProfile

## Description
3 net-new causes under the `sagemaker` service heading in the Studio describe path: DescribeUserProfile never serializes the EFS uid or the profile's AutoMountHomeEFS setting, and DescribeSpace's Url is a loopback address rather than an AWS-form Studio URL.

Cause 1 of 3 — DescribeUserProfile omits HomeEfsFileSystemUid and UserSettings.AutoMountHomeEFS (fixture sagemaker-studio-user-profile-create-describe-delete, step task#7).
AWS:      Smithy: DescribeUserProfile output models HomeEfsFileSystemUid (target EfsUid, @length 0..10, @pattern ^\d+$) and UserSettings; UserSettings.AutoMountHomeEFS is an enum whose 'DefaultAsDomain' value is documented as supported for user profiles, i.e. the effective setting a profile inherits from its domain. AWS assigns the EFS uid when the profile is created and echoes both members on describe.
Emulator: the 200 body carries neither — HomeEfsFileSystemUid is absent and UserSettings has no AutoMountHomeEFS.
Why:      a client reads HomeEfsFileSystemUid to address the profile's home directory on the domain's EFS volume and AutoMountHomeEFS to know whether that volume is mounted at all; both read as null for a profile AWS always populates, so EFS-targeted automation has nothing to key on and a typed SDK sees a missing enum.
Fix:      the sagemaker DescribeUserProfile serializer and user-profile state — assign an EFS uid at CreateUserProfile time and serialize it, and resolve/serialize UserSettings.AutoMountHomeEFS ('DefaultAsDomain' when the profile does not override the domain).
Traces:   sagemaker-studio-user-profile-create-describe-delete#task#7.

Cause 2 of 3 — DescribeUserProfile omits HomeEfsFileSystemUid across the listing and presigned-URL flows too (fixture sagemaker-studio-user-profile-listing-by-domain, step task#8).
AWS:      Smithy: as in cause 1, HomeEfsFileSystemUid is a modeled output member (EfsUid, @pattern ^\d+$) that AWS populates for every created profile, independent of how the profile was reached.
Emulator: absent from every such 200 describe (5 steps across 3 fixtures).
Why:      read-after-write on the uid is impossible anywhere in the profile lifecycle, including after UpdateUserProfile, so a client cannot confirm the profile's home-directory identity.
Fix:      same component as cause 1 — the uid must be part of stored profile state, not synthesized per response path.
Traces:   sagemaker-studio-user-profile-listing-by-domain#task#8, studio-domain-user-presigned-url-lifecycle#task#7, user-profile-update-execution-role#task#12, #task#14, #task#16.

Cause 3 of 3 — DescribeSpace's Url announces a loopback host instead of a Studio space URL (fixture sagemaker-space-describe-list-delete, step task#9).
AWS:      Smithy: DescribeSpace output models Url (String1024). Recorded behavior: AWS returns the space's Studio URL on an AWS-form Studio host for the domain (an https URL whose host is the domain's Studio endpoint, not a loopback address). The host and path shape are the requirement; the per-run domain id and space name are values from state.
Emulator: 'https://127.0.0.1:34785/_aws/sagemaker/domain/<domain-id>/studio/space/<space-name>' — the response announces 127.0.0.1 and a per-run port, an address that is not the one the caller reached the service on, so the replay flags it as a host the emulator does not own.
Why:      the URL is handed to a browser or a downstream client; a loopback literal resolves to the CALLER's machine, so following the returned URL cannot reach the space from any other host or container, and a client that only rewrites the host it dialed is given an address it never dialed.
Fix:      the URL composition in the sagemaker DescribeSpace handler — build the space URL from the externally reachable endpoint the request arrived on rather than a loopback literal.
Traces:   sagemaker-space-describe-list-delete#task#9, sagemaker-space-settings-update#task#9, #task#12, #task#14.

No open issue owns these clusters (the replay reports stub_path and owned_by empty for all three). The open issue 20261211T201138Z-sagemaker-describe-responses-carry-a-wrong-built-in.md describes the UserSettings.ExecutionRole omission for fixture user-profile-update-execution-role but does not carry these HomeEfsFileSystemUid / AutoMountHomeEFS / DescribeSpace replay keys; 20261210T100406Z-sagemaker-2-net-new-causes-describehyperparametertuningjob-omits-modeled.md covers CreatePresignedDomainUrl's AuthorizedUrl, not DescribeSpace's Url.

## Evidence
Cause 1 — sagemaker-studio-user-profile-create-describe-delete#task#7, DescribeUserProfile (both sides 200): $.HomeEfsFileSystemUid missing (expected a shaped value, got None); $.UserSettings.AutoMountHomeEFS missing (expected 'DefaultAsDomain', got None).
Cause 2 — sagemaker-studio-user-profile-listing-by-domain#task#8, DescribeUserProfile (both sides 200): $.HomeEfsFileSystemUid missing (expected a shaped value, got None). Same cluster: studio-domain-user-presigned-url-lifecycle#task#7, user-profile-update-execution-role#task#12, #task#14, #task#16.
Cause 3 — sagemaker-space-describe-list-delete#task#9, DescribeSpace (both sides 200): $.Url value_mismatch — expected a shaped Studio URL, got 'https://127.0.0.1:34785/_aws/sagemaker/domain/d-9aec8fcf9b88/studio/space/sim2real-probe-sagemaker-sp-622c4213'. Same cluster: sagemaker-space-settings-update#task#9, #task#12, #task#14.

## Steps to Reproduce
Cause 1:
1. CreateDomain, then CreateUserProfile(DomainId=<id>, UserProfileName=<name>).
2. DescribeUserProfile(DomainId=<id>, UserProfileName=<name>) — expect HTTP 200 with HomeEfsFileSystemUid set and UserSettings.AutoMountHomeEFS='DefaultAsDomain'. Observed: both members absent.

Cause 2:
1. As above, then reach the profile via ListUserProfiles(DomainIdEquals=<id>) / after UpdateUserProfile.
2. DescribeUserProfile — expect HomeEfsFileSystemUid present in every case. Observed: absent.

Cause 3:
1. CreateDomain, then CreateSpace(DomainId=<id>, SpaceName=<space>) and wait for InService.
2. DescribeSpace(DomainId=<id>, SpaceName=<space>) — expect Url to be an https Studio URL on the externally reachable endpoint for the domain. Observed: 'https://127.0.0.1:<port>/_aws/sagemaker/domain/<id>/studio/space/<space>'.
