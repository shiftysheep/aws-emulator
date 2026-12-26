Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3control.access-grant-get-reflects-every-member-create-set s3control.access-point-create-members-read-back-through-get-and-list s3control.access-point-tag-condition-denies-get-of-mismatched-tag-rejected s3control.access-point-tags-set-at-create-follow-tag-and-untag-on-its-arn s3control.batch-job-describe-reflects-every-member-create-set s3control.storage-lens-export-and-prefix-selection-members-read-back s3control.storage-lens-mismatched-prefix-delimiters-rejected s3control.storage-lens-tagging-fifty-one-tags-rejected s3control.storage-lens-tagging-put-replaces-create-time-tags
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control.access-grant-get-reflects-every-member-create-set|run#13|EgressRefused|s3c.get_access_grants_instance(AccountId=account)
Issue-Key: s3control.access-point-create-members-read-back-through-get-and-list|run#17|EgressRefused|s3c.create_access_point(
Issue-Key: s3control.access-point-tag-condition-denies-get-of-mismatched-tag-rejected|run#15|EgressRefused|s3c.create_access_point(AccountId=account, Name=name, Bucket=bucket, Tags=[
Issue-Key: s3control.access-point-tags-set-at-create-follow-tag-and-untag-on-its-arn|run#11|EgressRefused|s3c.create_access_point(
Issue-Key: s3control.batch-job-describe-reflects-every-member-create-set|run#28|EgressRefused|job_id = s3c.create_job(
Issue-Key: s3control.storage-lens-export-and-prefix-selection-members-read-back|run#15|EgressRefused|s3c.put_storage_lens_configuration(
Issue-Key: s3control.storage-lens-mismatched-prefix-delimiters-rejected|<lambda>#6|EgressRefused|code, message = _error(lambda: s3c.put_storage_lens_configuration(
Issue-Key: s3control.storage-lens-tagging-fifty-one-tags-rejected|run#4|EgressRefused|s3c.put_storage_lens_configuration(
Issue-Key: s3control.storage-lens-tagging-put-replaces-create-time-tags|run#5|EgressRefused|s3c.put_storage_lens_configuration(
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 2ee3d9702019ec4969c7215e1221dc5fc2f2545d

# REOPENS 20261216T221148Z-s3control-reopens-the-modeled-s3control-accountid-host-prefix-is.md: the modeled s3control {AccountId}. host prefix is still unserved — nine more account-scoped checks never reach the emulator (1 cause)

> _Note: this issue was identified against the code base at commit `2ee3d9702019ec4969c7215e1221dc5fc2f2545d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint

## Description
REOPENS 20261216T221148Z-s3control-reopens-the-modeled-s3control-accountid-host-prefix-is.md: its fix left the call refused.

This bundle has 1 cause; it must be closed.

Cause 1 of 1: the emulator serves no address for the account-id-prefixed s3control host that the API model mandates, so a compliant SDK request for an account-scoped s3control operation is never delivered at all.
Failing check ids for this cause: s3control.access-grant-get-reflects-every-member-create-set, s3control.access-point-create-members-read-back-through-get-and-list, s3control.access-point-tag-condition-denies-get-of-mismatched-tag-rejected, s3control.access-point-tags-set-at-create-follow-tag-and-untag-on-its-arn, s3control.batch-job-describe-reflects-every-member-create-set, s3control.storage-lens-export-and-prefix-selection-members-read-back, s3control.storage-lens-mismatched-prefix-delimiters-rejected, s3control.storage-lens-tagging-fifty-one-tags-rejected, s3control.storage-lens-tagging-put-replaces-create-time-tags.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, endpointPrefix 's3-control', sigv4Name 's3'). EVERY account-scoped operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as BOTH @httpHeader("x-amz-account-id") AND @hostLabel, target AccountId with @length(min 0, max 64) and @pattern "^\\d{12}$". Verified on this run's checkout for the exact operations these nine checks drive: CreateAccessPoint (PUT /v20180820/accesspoint/{Name}, endpoint.hostPrefix "{AccountId}."), GetAccessGrant (GET /v20180820/accessgrantsinstance/grant/{AccessGrantId}, endpoint.hostPrefix "{AccountId}."), DescribeJob (GET /v20180820/jobs/{JobId}, endpoint.hostPrefix "{AccountId}.", errors BadRequestException/NotFoundException/TooManyRequestsException/InternalServiceException), PutStorageLensConfiguration (PUT /v20180820/storagelens/{ConfigId}, endpoint.hostPrefix "{AccountId}.") and PutStorageLensConfigurationTagging (PUT /v20180820/storagelens/{ConfigId}/tagging, endpoint.hostPrefix "{AccountId}."). Every AWS SDK therefore prepends the caller's 12-digit account id and a dot to the resolved endpoint authority for every one of these calls, unconditionally: against real AWS the request is addressed to <account-id>.s3-control.<region>.amazonaws.com, and against a custom endpoint authority to <account-id>.<that authority>. AWS answers that host with the operation's modeled 200 body (CreateAccessPoint -> AccessPointArn/Alias; GetAccessGrant -> the grant members; DescribeJob -> Job) or its modeled refusal. In the host the account id is fixed text only in its POSITION (leading label, followed by a dot); its VALUE comes from the request — the AccountId member, which the harness takes from STS GetCallerIdentity — and must satisfy ^\d{12}$.

Emulator: the emulator announces and serves only the bare endpoint authority it is reached on. When the SDK applies the modeled host prefix, the resulting host is refused before any HTTP request is made. The replay reports, identically for all nine checks: 'CapabilityNotOffered: the target serves no address for <AccountId>.<endpoint-authority>' and simparity.egress.EgressRefused: "egress refused: '<AccountId>.<endpoint-authority>' is not the endpoint under test (<endpoint-authority>); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on". No HTTP status, no error code and no body is produced — the emulator announces no address for the host its own API contract requires clients to use. (In this run the refused host was 000000000000.127.0.0.1 against the authority 127.0.0.1; the account id value and the loopback authority are per-environment values and are NOT part of the requirement. The requirement is that <12-digit AccountId>.<served authority> is served.)

This is a reopen, not a new defect: 20261216T221148Z-s3control-reopens-the-modeled-s3control-accountid-host-prefix-is.md is marked fixed and claimed exactly this — that the modeled {AccountId}. host prefix would be served — and the call is still refused. Earlier fixed issues claiming the same ground include 20261127T121521Z-s3control-the-accountid-host-prefix-is-unserved-so.md, 20261209T152102Z-s3control-access-grants-checks-never-reach-the-emulator.md and 20261213T205706Z-s3control-reopens-s3control-access-grants-checks-still-never-reach.md. These nine check ids are net-new: none of them appears in the Issue-Trace-Ids of the open issue 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md, nor are they marked OWNED by any of the other open host-prefix issues this replay names (20261217T090630Z-s3control-reopens-the-modeled-s3control-accountid-host-prefix-is-c1af10.md, 20261218T095919Z-s3control-reopens-s3control-s-modeled-accountid-host-prefix-is.md, 20261124T090456Z-s3control-the-modeled-accountid-host-prefix-is-unserved.md, 20261203T211401Z-s3control-createaccesspoint-and-every-account-scoped-operation-is.md). A fixed issue never covers a failure, and those open issues do not carry these replay keys, so this cause is filed with its own.

Why: every SDK and CLI client of s3control is unusable against the emulator. boto3, the AWS CLI and all other AWS SDKs apply the modeled @endpoint hostPrefix unconditionally — a client cannot opt out — so instead of a response a client gets a name-resolution/connection failure for the entire account-scoped surface: access points (create/get/list, tags on the access point ARN, tag-condition authorization), Access Grants reads, Batch Operations DescribeJob, and Storage Lens configuration, export/prefix selection and tagging (including its 50-tag limit refusal). The emulator's own s3control handlers do answer when a request is addressed directly to the bare authority, so this is purely the front door: the behavior under test is never exercised and the whole service reads as broken to any real client.

Fix: the emulator's HTTP front door — the set of hostnames/authorities it announces it serves and its host-based request dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint, strip the leading account-id label before URI routing, and validate it against the x-amz-account-id header and the AccountId @hostLabel pattern ^\d{12}$, so that a host-prefixed request lands on exactly the same s3control operation handlers as a bare-authority request. This belongs in the emulator's endpoint/host-routing layer, not in any individual s3control operation handler; the handlers themselves are reached today and are not the defect here.

Traces: all nine failing check ids above, each reporting the identical pre-request egress refusal on <AccountId>.<endpoint-authority>.

## Evidence
Behavioral suite: 4/88 passed (4.5%); s3control 1/48 (2%), 47 failed. Of those 47, 38 are marked OWNED by open issues and skipped; the nine listed in trace_ids are unowned and all report the SAME pre-request failure, with no HTTP exchange at all:

  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Expected (AWS): the SDK call is delivered and answered. Per the on-disk Smithy model, botocore resolves the host for every one of these operations as '<AccountId>.' + the endpoint authority, because each operation carries endpoint.hostPrefix "{AccountId}." and AccountId is @hostLabel with @pattern ^\d{12}$ plus @httpHeader "x-amz-account-id":
  - CreateAccessPoint   PUT  /v20180820/accesspoint/{Name}                      hostPrefix {AccountId}.  -> 200 {AccessPointArn, Alias}
  - GetAccessGrant      GET  /v20180820/accessgrantsinstance/grant/{AccessGrantId} hostPrefix {AccountId}. -> 200 grant members
  - DescribeJob         GET  /v20180820/jobs/{JobId}                            hostPrefix {AccountId}.  -> 200 {Job}
  - PutStorageLensConfiguration        PUT /v20180820/storagelens/{ConfigId}         hostPrefix {AccountId}.  -> 200
  - PutStorageLensConfigurationTagging PUT /v20180820/storagelens/{ConfigId}/tagging hostPrefix {AccountId}.  -> 200
AWS serves <account-id>.s3-control.<region>.amazonaws.com and returns the modeled body or the modeled refusal.

Actual (emulator): nothing is served on the host-prefixed address, so the call fails at address resolution. There is no HTTP status, no error code and no response body to compare — the divergence is that the emulator refuses to offer the address its own API contract requires.

Message parts: in 'the target serves no address for <host>' and "egress refused: '<host>' is not the endpoint under test (<authority>)", the fixed text is the refusal phrasing itself; <host> is '<AccountId>.<authority>' where AccountId is the value from the request (the 12-digit account the harness's STS GetCallerIdentity returns) and <authority> is the endpoint under test. The literals 000000000000 and 127.0.0.1 observed in this run are per-environment values and are not part of the requirement.

That the s3control handlers exist and answer is shown by the bare-authority wire corpus reaching them; only the host-prefixed address is unserved. Note also that each of these nine checks asserts real response-shape or refusal behavior beyond reachability (e.g. storage-lens-tagging-fifty-one-tags-rejected expects the 50-tag limit refusal, access-point-create-members-read-back-through-get-and-list expects a mixed PublicAccessBlockConfiguration to read back as stored rather than as the all-true default); none of that can be evaluated until the front door routes the request.

## Steps to Reproduce
1. Clone the repo and boot the emulator. Confirm the s3control endpoint answers on the BARE authority, e.g. PUT /v20180820/storagelens/<config-id> with header 'x-amz-account-id: <12-digit account id>' addressed directly to the emulator's authority.
2. With boto3, build a client for s3control pointed at the emulator's endpoint URL and call any account-scoped operation driven by the nine checks, e.g.:
     s3control.create_access_point(AccountId=<account id>, Name=<name>, Bucket=<bucket>, PublicAccessBlockConfiguration={...})
     s3control.describe_job(AccountId=<account id>, JobId=<job id>)
     s3control.put_storage_lens_configuration(AccountId=<account id>, ConfigId=<id>, StorageLensConfiguration={...})
     s3control.get_access_grant(AccountId=<account id>, AccessGrantId=<id>)
3. Observe that botocore applies the modeled @endpoint(hostPrefix "{AccountId}.") and addresses '<account id>.<emulator authority>'. The request never reaches the emulator; under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' / EgressRefused, with no HTTP status, error code or body.
4. Verify the same request succeeds when the host prefix is stripped by hand (address the bare authority with the same path, headers and body), proving the handlers are reachable and only the front door's announced host set is wrong.
5. Fix: make the emulator announce and route '<12-digit AccountId>.<authority>' for the s3control endpoint, stripping the leading account-id label before URI routing and validating it against the x-amz-account-id header and the ^\d{12}$ @hostLabel pattern.
6. Re-replay every check id in trace_ids and confirm each one is delivered and then asserts the operation's modeled response (success body members, or the modeled refusal status/code/message) rather than failing at address resolution.
