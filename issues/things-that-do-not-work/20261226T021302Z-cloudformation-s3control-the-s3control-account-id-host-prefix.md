Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3control.deploy-s3-access-point-lifecycle
Issue-Key: cloudformation__s3control.deploy-s3-access-point-lifecycle|_list_all#15|EgressRefused|page = call(**kw, **({"NextToken": token} if token else {}))
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# cloudformation__s3control: the s3control account-id host prefix is unserved, so the access point deploy lifecycle check never reaches the emulator

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint

## Description
Cause 1 of 1: every s3control call an SDK makes is addressed at '<12-digit account id>.<endpoint authority>' because of the modeled host prefix, and the emulator announces only the bare authority, so the request is refused before any HTTP exchange.
Failing check id: cloudformation__s3control.deploy-s3-access-point-lifecycle.

AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml): every account-scoped operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (target AccountId, @pattern ^\\d{12}$) — CreateAccessPoint (PUT /v20180820/accesspoint/{Name}, Name @required @httpLabel @length 3..255, Bucket @required), GetAccessPoint, ListAccessPoints, DeleteAccessPoint. An SDK therefore resolves the endpoint to '<account id>.<authority>' (against real AWS: <account-id>.s3-control.<region>.amazonaws.com) and AWS answers there with the operation's modeled body or its modeled refusal (e.g. NoSuchAccessPoint 'The specified accesspoint does not exist' after a delete). The account id is fixed only in its position; its value comes from the request's AccountId member, and the authority is whatever endpoint the emulator is reached on.
Emulator: only the bare authority is served, so the host-prefixed address is refused before a request is sent — 'CapabilityNotOffered: the target serves no address for <account-id>.<authority>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<authority>' is not the endpoint under test (<authority>)". There is no HTTP status, no error code and no body. (Observed in this run as 000000000000.127.0.0.1 against 127.0.0.1 — both parts are per-environment values, not requirements.)
Why: a client that deploys an access point with CloudFormation and then drives its lifecycle through s3control (get, list, delete, re-read for the not-found refusal) gets a connection failure instead of any response; the entire s3control control plane is unreachable from any SDK or CLI.
Fix: the emulator's HTTP front door (the set of announced authorities plus host-based dispatch) must accept and strip the modeled '{AccountId}.' prefix for the s3control endpoint, validate it against the ^\\d{12}$ @hostLabel pattern and the x-amz-account-id header, and route to the same s3control handlers a bare-authority request reaches.
Traces: cloudformation__s3control.deploy-s3-access-point-lifecycle.

Related but NOT covering this check: open issues 20261117T130148Z-cloudformation-s3control-the-s3control-accountid-host-prefix-is.md and 20261214T072137Z-cloudformation-s3control-reopens-the-s3control-accountid-host-prefix-is-still.md own other checks under this heading; neither carries this check's replay key.

## Evidence
Behavioral suite: cloudformation__s3control 0/7; this failure is unowned.

[mismatch] cloudformation__s3control.deploy-s3-access-point-lifecycle
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(...)
    File "egress.py", line 317, in refuse -> raise EgressRefused(...)
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Expected: the s3control lifecycle calls (create_access_point / get_access_point / list_access_points / delete_access_point with AccountId=<12-digit account id>) are delivered to the emulator at '<account id>.<authority>' and answer their modeled bodies, and the post-delete read answers the modeled NoSuchAccessPoint refusal.
Actual: no status, no error code, no body — the address itself is refused, so the emulator is never asked.

## Steps to Reproduce
1. Boot the emulator.
2. Deploy a stack carrying an AWS::S3::Bucket and an AWS::S3::AccessPoint on it.
3. Call s3control.get_access_point(AccountId=<12-digit account id>, Name=<the deployed name>); botocore resolves the endpoint to '<account id>.<authority>' per @endpoint(hostPrefix "{AccountId}.").
4. Observe the request is never delivered: 'the target serves no address for <account id>.<authority>'.
5. After the fix the host-prefixed request must route to the s3control handlers, answer the modeled response for each lifecycle call, and answer NoSuchAccessPoint after the delete.
6. Re-replay cloudformation__s3control.deploy-s3-access-point-lifecycle.
