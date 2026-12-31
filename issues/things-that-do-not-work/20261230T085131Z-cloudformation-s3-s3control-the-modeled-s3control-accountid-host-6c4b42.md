Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket
Issue-Key: cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects|run#12|EgressRefused|described = s3c.get_access_point(AccountId=ctx.account, Name=point)
Issue-Key: cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket|run#20|EgressRefused|described = s3c.get_access_point(AccountId=ctx.account, Name=point)
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: c9eddc96c64a4d19b210b075158450f62031b555

# cloudformation__s3__s3control: the modeled s3control {AccountId}. host prefix is unserved, so two more CFN access-point checks never reach s3control (1 cause)

> _Note: this issue was identified against the code base at commit `c9eddc96c64a4d19b210b075158450f62031b555`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPoint

## Description
Two further checks under this heading deploy an AWS::S3::AccessPoint with CloudFormation, read the stack outputs (which now resolve), and then verify the access point at its owning service with s3control GetAccessPoint / ListTagsForResource. Both die before that request is ever delivered. This bundle has 1 cause.

Cause 1 of 1: the modeled s3control account-id host prefix ({AccountId}.<endpoint authority>) is not an address the emulator serves, so no account-scoped s3control request is delivered.
Failing check ids: cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects, cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket.
AWS: Smithy (services/service-com-amazonaws-s3control-awss3controlservicev20180820, restXml, sigv4Name 's3'): GetAccessPoint is GET /v20180820/accesspoint/{Name} with @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (target AccountId, @required, @pattern ^\d{12}$). ListTagsForResource is GET /v20180820/tags/{ResourceArn+} with the identical @endpoint(hostPrefix "{AccountId}.") plus the same AccountId header/hostLabel pair; every account-scoped operation of the service carries that trait pair. An SDK therefore addresses '<12-digit account id>.<endpoint authority>' (against real AWS <account-id>.s3-control.<region>.amazonaws.com) and AWS answers there with the operation's modeled 200 body — GetAccessPointResult (Name, Bucket, NetworkOrigin, Alias @length max 63 @pattern ^[0-9a-z\-]{63}$, AccessPointArn, BucketAccountId, ...) or ListTagsForResourceResult (Tags, @length max 50) — or with the operation's modeled refusal (e.g. NoSuchAccessPoint "The specified accesspoint does not exist" for a name the account does not hold). The account id is fixed only in its POSITION in the host; its value comes from the request's AccountId member, and the authority itself is per-environment.
Emulator: only the bare authority is announced and served, so the host-prefixed address is refused by the client before any HTTP request is made — 'CapabilityNotOffered: the target serves no address for <account-id>.<authority>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<authority>' is not the endpoint under test (<authority>); an emulator run may reach only the emulator". There is no HTTP status, no error code and no body at all. (The host observed in this run, 000000000000.127.0.0.1, is per-environment in both parts; only the '<account-id>.' prefix form is the requirement.)
Why: a client that templates an access point with CloudFormation and then verifies it, reads its tags, or uses it through s3control gets a connection/resolution failure instead of a response. The entire account-scoped control-plane surface of s3control is unreachable from any SDK or CLI, so no cross-service CloudFormation->s3control workflow can be written against the emulator.
Fix: the emulator's HTTP front door — the set of authorities it announces plus its host-based dispatch — must accept, strip and validate the modeled '{AccountId}.' prefix for the s3control endpoint (checking it against the x-amz-account-id header and the ^\d{12}$ @hostLabel pattern) and route such a request to the same s3control handlers as a bare-authority request.
Note: this is the same root cause as the still-open issues 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md and 20261227T212554Z-cloudformation-s3-s3control-the-s3control-accountid-host-prefix.md, but neither carries a replay key for these two checks (the suite reports both as unowned): the first issue's keys for this heading record an EARLIER failure (KeyError 'OutputValue' while reading stack outputs) that no longer occurs, and the second names two different checks. Filing these so the two checks are carried by a replay key.
Traces: the two failing check ids above (also in trace_ids).

## Evidence
Behavioral suite: 4/88 passed (4.5%). cloudformation__s3__s3control 0/12; these two checks are the ones reported with no owning issue.

Both checks, identical pre-request failure:
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(
    File "egress.py", line 317, in refuse -> raise EgressRefused(
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Failing call in deploy-access-point-alias-of-longest-name-serves-bucket-objects:
  described = s3c.get_access_point(AccountId=ctx.account, Name=point)
  (reached after stack_create_complete and after describe_stacks returned the DoorAlias Output)
Failing call in deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket:
  described = s3c.get_access_point(AccountId=ctx.account, Name=point)
  followed by s3c.list_tags_for_resource(AccountId=ctx.account, ResourceArn=arn)

Expected: the request is delivered to '<12-digit account id>.<authority>' and answers 200 with the modeled GetAccessPointResult (Bucket equal to the templated bucket, Alias at most 63 chars matching ^[0-9a-z\-]{63}$ and equal to the stack's Fn::GetAtt Alias output) / ListTagsForResourceResult (the declared Tags plus the stack tag and the aws:cloudformation:stack-name, :stack-id and :logical-id system tags), or the modeled refusal for a name the account does not hold.
Actual: no HTTP request is made at all — no status, no error code, no body; the address is refused by the client because the emulator serves only the bare authority.

## Steps to Reproduce
1. Boot the emulator.
2. Deploy a CloudFormation stack whose Resources are an AWS::S3::Bucket and an AWS::S3::AccessPoint on it ({"Bucket": {"Ref": <bucket logical id>}, "Name": <access point name>, optionally "Tags": [...]}), with an Output for {"Fn::GetAtt": [<ap>, "Alias"]} or [<ap>, "Arn"]; wait for CREATE_COMPLETE.
3. Read the outputs with describe_stacks (these resolve), then call s3control.get_access_point(AccountId=<the caller's 12-digit account id>, Name=<the access point name>) and s3control.list_tags_for_resource(AccountId=<same>, ResourceArn=<the access point ARN>).
4. Observe botocore addresses '<account id>.<endpoint authority>' per @endpoint(hostPrefix "{AccountId}.") and the request is never delivered (CapabilityNotOffered / EgressRefused: no address served for that host).
5. After the fix, that host-prefixed request must route to the s3control handlers and answer the modeled GetAccessPointResult and ListTagsForResourceResult; then re-replay both check ids in trace_ids.
