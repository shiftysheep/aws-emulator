Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3control.deploy-access-point-alias-delete-bucket-rejected cloudformation__s3__s3control.deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place
Issue-Key: cloudformation__s3__s3control.deploy-access-point-alias-delete-bucket-rejected|run#10|EgressRefused|point = s3c.get_access_point(AccountId=ctx.account, Name=out["HatchName"])
Issue-Key: cloudformation__s3__s3control.deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place|run#9|EgressRefused|first_arn = s3c.get_access_point(AccountId=ctx.account, Name=first)["AccessPointArn"]
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 9d21ae87e98273dea022668630508e4fcc5451df

# cloudformation__s3__s3control: the s3control {AccountId}. host prefix is unserved, so two more CFN access-point checks never reach s3control (1 cause)

> _Note: this issue was identified against the code base at commit `9d21ae87e98273dea022668630508e4fcc5451df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPoint

## Description
Two checks under this heading deploy an AWS::S3::AccessPoint with CloudFormation, read the stack's outputs (which now resolve), and then verify the access point at its owning service with s3control GetAccessPoint. Both die before that call is ever delivered. This bundle has 1 cause.

Cause 1 of 1: the modeled s3control account-id host prefix ({AccountId}.<endpoint authority>) is not an address the emulator serves, so no account-scoped s3control request is delivered.
Failing check ids: cloudformation__s3__s3control.deploy-access-point-alias-delete-bucket-rejected, cloudformation__s3__s3control.deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place.
AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, sigv4Name 's3'): GetAccessPoint is GET /v20180820/accesspoint/{Name} with @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (target AccountId, @pattern ^\d{12}$, @required). Every account-scoped operation of the service carries the same trait pair (ListTagsForResource, CreateAccessPoint, DeleteAccessPoint, ...). An SDK therefore addresses '<12-digit account id>.<endpoint authority>' (against real AWS <account-id>.s3-control.<region>.amazonaws.com) and AWS answers there with the operation's modeled 200 body, or its modeled refusal (e.g. NoSuchAccessPoint "The specified accesspoint does not exist" for a name the account does not hold). The account id is fixed only in its position in the host; its value comes from the request's AccountId member.
Emulator: only the bare authority is announced/served, so the host-prefixed address is refused before any HTTP request is made — 'CapabilityNotOffered: the target serves no address for <account-id>.<authority>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<authority>' is not the endpoint under test (<authority>)". There is no HTTP status, no error code and no body at all. (The host observed in this run, 000000000000.127.0.0.1, is per-environment in both parts; only the '<account-id>.' prefix form is the requirement.)
Why: a client that templates an access point and then verifies or uses it through s3control gets a connection/resolution failure instead of a response; the entire account-scoped control-plane surface of s3control is unreachable from any SDK or CLI, and cross-service CloudFormation→s3control workflows cannot be written against the emulator at all.
Fix: the emulator's HTTP front door (the set of authorities it announces plus its host-based dispatch) must accept, strip and validate the modeled '{AccountId}.' prefix for the s3control endpoint — checking it against the x-amz-account-id header and the ^\d{12}$ @hostLabel pattern — and route such a request to the same s3control handlers as a bare-authority request.
Note: this is the same root cause as Cause 1 of the still-open issue 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md, but that issue's replay keys for these two checks record their EARLIER failure (KeyError: 'OutputValue' while reading the stack outputs, its Cause 2), which no longer occurs: both checks now get past the outputs and fail on the host-prefixed s3control call, so neither check is carried by an existing replay key.
Traces: the two failing check ids above (also in trace_ids).

## Evidence
Behavioral suite: 4/88 passed. cloudformation__s3__s3control 0/12; these two checks are reported unowned.

Both checks, identical pre-request failure:
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(...)
    File "egress.py", line 317, in refuse -> raise EgressRefused(...)
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Failing call in deploy-access-point-alias-delete-bucket-rejected:
  point = s3c.get_access_point(AccountId=ctx.account, Name=out["HatchName"])
  (reached after describe_stacks returned both Outputs with values, i.e. past the earlier KeyError)
Failing call in deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place:
  first_arn = s3c.get_access_point(AccountId=ctx.account, Name=first)["AccessPointArn"]

Expected: the request is delivered to '<12-digit account id>.<authority>' and answers 200 with the modeled GetAccessPointResult (Name, Bucket, Alias, AccessPointArn, BucketAccountId, ...), or the modeled refusal for a name the account does not hold.
Actual: no HTTP request is made at all — no status, no error code, no body; the address is refused by the client because the emulator serves only the bare authority.

## Steps to Reproduce
1. Boot the emulator.
2. Deploy a CloudFormation stack whose Resources are an AWS::S3::Bucket and an AWS::S3::AccessPoint on it ({"Bucket": {"Ref": <bucket logical id>}}), with Outputs for {"Ref": <ap>} and {"Fn::GetAtt": [<ap>, "Alias"]}; wait for CREATE_COMPLETE.
3. Read the outputs with describe_stacks (these now resolve) and call s3control.get_access_point(AccountId=<the caller's 12-digit account id>, Name=<the output's access point name>).
4. Observe botocore addresses '<account id>.<endpoint authority>' per @endpoint(hostPrefix "{AccountId}.") and the request is never delivered (egress refused / no address served).
5. After the fix, that host-prefixed request must route to the s3control handlers and answer the modeled GetAccessPointResult; then re-replay both check ids in trace_ids.
