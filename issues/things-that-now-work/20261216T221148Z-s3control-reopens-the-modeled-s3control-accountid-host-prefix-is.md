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
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# REOPENS: the modeled s3control {AccountId}. host prefix is still unserved — nine more account-scoped checks never reach the emulator (1 cause)

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint

## Description
REOPENS 20261209T152102Z-s3control-access-grants-checks-never-reach-the-emulator.md: its fix left the call refused. The same front-door defect that issue claimed to fix — and that 20261127T121521Z-s3control-the-accountid-host-prefix-is-unserved-so.md also claimed to fix — still refuses every account-scoped s3control call, now observed on nine further behavioral checks whose replay keys no open issue carries. (The open issues 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md and 20261203T211401Z-s3control-createaccesspoint-and-every-account-scoped-operation-is.md describe the same front door but do not carry these nine checks' replay keys, so they do not cover them.)

This bundle has 1 cause; it must be closed.

Cause 1 of 1: the emulator announces/serves no address for the account-id-prefixed s3control host that the API model mandates, so a compliant SDK request for ANY account-scoped s3control operation is never delivered. Failing check ids: s3control.access-grant-get-reflects-every-member-create-set, s3control.access-point-create-members-read-back-through-get-and-list, s3control.access-point-tag-condition-denies-get-of-mismatched-tag-rejected, s3control.access-point-tags-set-at-create-follow-tag-and-untag-on-its-arn, s3control.batch-job-describe-reflects-every-member-create-set, s3control.storage-lens-export-and-prefix-selection-members-read-back, s3control.storage-lens-mismatched-prefix-delimiters-rejected, s3control.storage-lens-tagging-fifty-one-tags-rejected, s3control.storage-lens-tagging-put-replaces-create-time-tags.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, endpointPrefix 's3-control', sigv4Name 's3'): every account-scoped operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as BOTH @httpHeader("x-amz-account-id") and @hostLabel, target AccountId with pattern ^\d{12}$ and @length max 64. Verified on the operations these nine checks drive: CreateAccessPoint (PUT /v20180820/accesspoint/{Name}, endpoint.hostPrefix "{AccountId}."), GetAccessGrant (GET /v20180820/accessgrantsinstance/grant/{AccessGrantId}, endpoint.hostPrefix "{AccountId}."), DescribeJob (GET /v20180820/jobs/{JobId}, endpoint.hostPrefix "{AccountId}.", errors BadRequestException/NotFoundException/InternalServiceException/TooManyRequestsException), PutStorageLensConfigurationTagging (PUT /v20180820/storagelens/{ConfigId}/tagging, endpoint.hostPrefix "{AccountId}."). An AWS SDK therefore prepends the request's 12-digit AccountId and a dot to the resolved endpoint authority for every such call: against real AWS the request goes to <account-id>.s3-control.<region>.amazonaws.com, and against a custom endpoint authority to <account-id>.<that authority>, where AWS answers the operation's modeled 200 body or its modeled refusal. The '<12-digit account id>.' segment is fixed only in its POSITION; its value is taken from the request's AccountId member, never from any one recording.

Emulator: the emulator offers only the bare endpoint authority it is reached on. The moment the SDK applies the modeled host prefix the address is refused before any HTTP request is made: 'CapabilityNotOffered: the target serves no address for <account-id>.<endpoint-host>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<endpoint-host>' is not the endpoint under test (<endpoint-host>); an emulator run may reach only the emulator". No HTTP status, no error code and no body is produced — the emulator announces no address for the host its own API contract obliges clients to use. (In this run the host was 000000000000.127.0.0.1; the account id and the loopback authority are per-environment values, the requirement is that <AccountId>.<served authority> is served and routed, not those literals.)

Why: every SDK/CLI client of s3control is unusable against the emulator. boto3, the AWS CLI and all other AWS SDKs apply the modeled hostPrefix unconditionally, so a client gets an address-resolution/connection failure rather than a response — it cannot create an access point, describe a Batch Operations job, read an access grant, or put/read a Storage Lens configuration at all. Consequently none of the behaviors these nine checks assert can even be reached: the create-time member round-trips of CreateAccessPoint/GetAccessPoint/ListAccessPoints, GetAccessGrant and DescribeJob; the access-point tag lifecycle on its ARN and the tag-condition denial of a mismatched tag; the Storage Lens export/prefix-selection member round-trip; the Storage Lens validation refusals (mismatched prefix delimiters, a 51st tag exceeding the modeled 50-tag bound); and PutStorageLensConfigurationTagging replacing create-time tags wholesale.

Fix: the emulator's HTTP front door — the set of authorities it announces it serves and its host-based request dispatch — must accept and route the modeled '{AccountId}.' host prefix for the s3control endpoint, validate the label against the x-amz-account-id header and the AccountId @hostLabel pattern ^\d{12}$, and land such requests on the very same s3control handlers a bare-authority request reaches. It is one front-door/endpoint-resolution change, not nine handler changes. Only once requests are delivered can the per-operation validation and serialization the nine checks assert be exercised: the Storage Lens input validation (prefix-delimiter consistency, the StorageLensTags 50-entry bound) and the access-point / job / access-grant response serializers.

Traces: see the nine failing check ids above; all nine report the identical pre-request EgressRefused on <account-id>.<endpoint-host>, each on the first account-scoped s3control call the check makes.

## Evidence
Behavioral suite: 1/88 passed (1.1%); s3control 0/48. The nine s3control checks not marked OWNED/ALREADY FILED all report the same pre-request failure, e.g.:

  #### [mismatch] s3control.access-point-create-members-read-back-through-get-and-list
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

  #### [mismatch] s3control.access-grant-get-reflects-every-member-create-set          (identical EgressRefused)
  #### [mismatch] s3control.access-point-tag-condition-denies-get-of-mismatched-tag-rejected (identical)
  #### [mismatch] s3control.access-point-tags-set-at-create-follow-tag-and-untag-on-its-arn (identical)
  #### [mismatch] s3control.batch-job-describe-reflects-every-member-create-set         (identical)
  #### [mismatch] s3control.storage-lens-export-and-prefix-selection-members-read-back  (identical)
  #### [mismatch] s3control.storage-lens-mismatched-prefix-delimiters-rejected          (identical)
  #### [mismatch] s3control.storage-lens-tagging-fifty-one-tags-rejected                (identical)
  #### [mismatch] s3control.storage-lens-tagging-put-replaces-create-time-tags          (identical)

Expected: botocore resolves the host for each of these operations as '<AccountId>.' + the endpoint authority (CreateAccessPoint, GetAccessGrant, DescribeJob and PutStorageLensConfigurationTagging all carry endpoint.hostPrefix "{AccountId}."; AccountId is @hostLabel, pattern ^\d{12}$) and that host answers the operation's modeled 200 body or its modeled refusal.

Actual: nothing is served on the host-prefixed address, so the call fails at address resolution — no HTTP status, no error code, no body. The account id (000000000000) and the authority (127.0.0.1) in the message are per-run values; the requirement is that the served authority prefixed with '<12-digit account id>.' is served and routed.

Regression context: the fixed issues 20261209T152102Z-s3control-access-grants-checks-never-reach-the-emulator.md and 20261127T121521Z-s3control-the-accountid-host-prefix-is-unserved-so.md both claimed this front door was fixed for service token 's3control'; the call is still refused identically, so this reopens that fix.

None of these nine check ids appear in the Issue-Trace-Ids / Issue-Key lines of the open s3control front-door issues (20261116T222947Z-..., 20261203T211401Z-..., 20261124T090456Z-...), which is why the replay reports them as unowned.

## Steps to Reproduce
1. Clone the repo and boot the emulator; confirm the s3control endpoint answers on the BARE authority (e.g. GET /v20180820/accesspoint with header x-amz-account-id: <12-digit account id>).
2. With boto3, create an s3control client against the emulator's endpoint and call any account-scoped operation, e.g. s3control.create_access_point(AccountId=<account id>, Name=<name>, Bucket=<bucket>), s3control.describe_job(AccountId=<account id>, JobId=<job id>), s3control.get_access_grant(AccountId=<account id>, AccessGrantId=<id>) or s3control.put_storage_lens_configuration_tagging(AccountId=<account id>, ConfigId=<id>, Tags=[...]).
3. Observe that botocore applies the modeled @endpoint(hostPrefix "{AccountId}.") and addresses '<account id>.<emulator authority>'; the request never reaches the emulator — under the harness it is refused with 'CapabilityNotOffered: the target serves no address for <account id>.<authority>' and simparity.egress.EgressRefused, with no HTTP status, error code or body.
4. Fix the front door: accept and route '<12-digit account id>.<served authority>' to the same s3control handlers, validating the host label against the x-amz-account-id header and the ^\d{12}$ pattern.
5. Then verify the behaviors the checks assert — CreateAccessPoint/GetAccessPoint/ListAccessPoints, GetAccessGrant and DescribeJob round-tripping every member set at create; access-point tags set at create following TagResource/UntagResource on the access-point ARN and an access-point tag condition denying a mismatched-tag Get; Storage Lens export/prefix-selection members reading back; PutStorageLensConfiguration refusing mismatched prefix delimiters; Storage Lens tagging refusing a 51st tag against the modeled 50-entry bound; and PutStorageLensConfigurationTagging replacing create-time tags wholesale.
6. Re-replay all nine check ids listed in trace_ids.
