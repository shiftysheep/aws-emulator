Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration
Issue-Key: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control|run#12|EgressRefused|before = s3c.get_access_point(AccountId=ctx.account, Name=point)
Issue-Key: cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration|run#18|EgressRefused|open_ap = s3c.get_access_point(AccountId=ctx.account, Name=open_point)
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# cloudformation__s3: the s3control account-id host prefix is unserved, so no access point can be verified through s3control after a stack deploy

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPoint

## Description
Cause 1 of 1: every s3control call an SDK makes is addressed at '<12-digit account id>.<endpoint authority>' because of the modeled host prefix, and the emulator announces only the bare authority, so the request is refused before any HTTP exchange.
Failing check ids: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control, cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml): every account-scoped operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (target AccountId, @pattern ^\\d{12}$) — e.g. CreateAccessPoint (PUT /v20180820/accesspoint/{Name}, Name @httpLabel @required) and GetAccessPoint. An SDK therefore resolves the endpoint to '<account id>.<authority>' (against real AWS: <account-id>.s3-control.<region>.amazonaws.com) and AWS answers there with the operation's modeled body, or its modeled refusal (here: the BucketAlreadyOwnedByYou-style 'Your previous request to create the named accesspoint succeeded and you already own it.'). The account id is fixed only in its position; its value comes from the request's AccountId member, and the authority is whatever endpoint the emulator is reached on.
Emulator: only the bare authority is served, so the host-prefixed address is refused by the runner's egress guard before a request is sent — 'CapabilityNotOffered: the target serves no address for <account-id>.<authority>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<authority>' is not the endpoint under test (<authority>)". There is no HTTP status, no error code and no body at all. (Observed in this run as 000000000000.127.0.0.1 against 127.0.0.1 — both parts are per-environment values, not requirements.)
Why: a client that deploys an AWS::S3::AccessPoint with CloudFormation and then reads it back, or creates one directly, gets a connection failure instead of the modeled response or the modeled refusal; the entire s3control control plane is unreachable from any SDK or CLI, so neither the success path (NetworkOrigin derived from VpcConfiguration) nor the name-already-held refusal can ever be observed.
Fix: the emulator's HTTP front door (the set of announced authorities plus host-based dispatch) must accept and strip the modeled '{AccountId}.' prefix for the s3control endpoint, validate it against the ^\\d{12}$ @hostLabel pattern and the x-amz-account-id header, and route to the same s3control handlers a bare-authority request reaches.
Traces: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control, cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration.

Related but NOT covering these: open issues 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md, 20261117T130148Z-cloudformation-s3control-the-s3control-accountid-host-prefix-is.md and 20261218T095919Z-s3control-reopens-s3control-s-modeled-accountid-host-prefix-is.md describe the same front-door gap under other service headings; neither carries these two checks' replay keys.

## Evidence
Behavioral suite: cloudformation__s3 0/2, both unowned.

[mismatch] cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control
[mismatch] cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(...)
    File "egress.py", line 317, in refuse -> raise EgressRefused(...)
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator.

Expected: the s3control call (create_access_point / get_access_point with AccountId=<12-digit account id>) is delivered to the emulator at '<account id>.<authority>' and answers either its modeled 200 body (GetAccessPoint reporting Bucket, Alias, NetworkOrigin 'VPC' when VpcConfiguration was supplied, 'Internet' otherwise) or the modeled refusal the check asserts — code with message "Your previous request to create the named accesspoint succeeded and you already own it." for a name already held.
Actual: no status, no error code, no body — the address itself is refused, so the emulator is never asked.

## Steps to Reproduce
1. Boot the emulator.
2. Deploy a stack with an AWS::S3::Bucket and an AWS::S3::AccessPoint named on that bucket; wait for CREATE_COMPLETE.
3. Call s3control.get_access_point(AccountId=<12-digit account id>, Name=<the deployed name>) (or create_access_point with the same name to see the already-owned refusal). botocore resolves the endpoint to '<account id>.<authority>' per @endpoint(hostPrefix "{AccountId}.").
4. Observe the request is never delivered: 'the target serves no address for <account id>.<authority>'.
5. After the fix, the host-prefixed request must route to the s3control handlers and answer the modeled body / modeled refusal.
6. Re-replay both check ids in trace_ids.
