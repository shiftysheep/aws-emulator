Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3control.deploy-s3-multi-region-access-point-and-policy-lifecycle cloudformation__s3control.deploy-s3-multi-region-access-point-missing-bucket-rejected cloudformation__s3control.deploy-s3-storage-lens-and-group-lifecycle
Issue-Key: cloudformation__s3control.deploy-s3-multi-region-access-point-and-policy-lifecycle|run#11|EgressRefused|got = s3c.get_multi_region_access_point(AccountId=account, Name=mrap_name)["AccessPoint"]
Issue-Key: cloudformation__s3control.deploy-s3-multi-region-access-point-missing-bucket-rejected|<lambda>#13|EgressRefused|expect_error(lambda: s3c.get_multi_region_access_point(AccountId=account, Name=bad_mrap),
Issue-Key: cloudformation__s3control.deploy-s3-storage-lens-and-group-lifecycle|stack_outputs#11|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 9d21ae87e98273dea022668630508e4fcc5451df

# cloudformation__s3control: 2 causes — REOPENS the unserved s3control {AccountId}. host prefix (MRAP checks), and AWS::S3::StorageLens/StorageLensGroup stack Outputs come back with no OutputValue

> _Note: this issue was identified against the code base at commit `9d21ae87e98273dea022668630508e4fcc5451df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMultiRegionAccessPoint

## Description
REOPENS 20261213T003356Z-cloudformation-s3control-the-modeled-s3control-accountid-host-prefix.md: its fix left the call refused. Three unowned checks under this heading deploy S3 Control resources with CloudFormation and then read them back at s3control. They fail for two distinct reasons. This bundle has 2 causes; both must be closed.

Cause 1 of 2: the modeled s3control account-id host prefix ({AccountId}.<endpoint authority>) is still not an address the emulator serves, so no account-scoped s3control request is delivered — here the Multi-Region Access Point verification calls.
Failing check ids: cloudformation__s3control.deploy-s3-multi-region-access-point-and-policy-lifecycle, cloudformation__s3control.deploy-s3-multi-region-access-point-missing-bucket-rejected.
AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml, sigv4Name 's3'): GetMultiRegionAccessPoint is GET /v20180820/mrap/instances/{Name+} with @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (@required, @pattern ^\d{12}$); GetMultiRegionAccessPointPolicy and GetMultiRegionAccessPointPolicyStatus carry the same trait pair, as does every other account-scoped operation. An SDK addresses '<12-digit account id>.<endpoint authority>' (against real AWS <account-id>.s3-control.<region>.amazonaws.com) and AWS answers there with the modeled 200 body (MultiRegionAccessPointReport with Name/Alias/Status/CreatedAt/Regions) or the modeled refusal NoSuchMultiRegionAccessPoint "The specified Multi-Region Access Point does not exist." — fixed text, no variable part — for a name the account does not hold. The account id is fixed only in its position in the host; its value comes from the request's AccountId member.
Emulator: only the bare authority is announced/served, so the host-prefixed address is refused before any HTTP request — 'CapabilityNotOffered: the target serves no address for <account-id>.<authority>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<authority>' is not the endpoint under test (<authority>)". No status, no error code, no body. (Observed host 000000000000.127.0.0.1: both parts are per-environment values; only the '<account-id>.' prefix form is the requirement.) The CloudFormation half of both checks now passes — the MRAP stack reaches CREATE_COMPLETE with resolved Outputs, and the bad-bucket stack reaches ROLLBACK_COMPLETE with the expected handler reason — so the host prefix is the only thing between these checks and a pass.
Why: a client that deploys an AWS::S3::MultiRegionAccessPoint (or any s3control resource) and verifies it at the owning service gets a connection/resolution failure instead of a response; the whole account-scoped s3control control plane is unreachable from any SDK or CLI.
Fix: the emulator's HTTP front door (announced authorities + host-based dispatch) must accept, strip and validate the modeled '{AccountId}.' prefix for the s3control endpoint against the x-amz-account-id header and the ^\d{12}$ @hostLabel pattern, routing to the same s3control handlers as a bare-authority request. Open issues 20261214T072137Z-cloudformation-s3control-reopens-the-s3control-accountid-host-prefix-is-still.md and 20261117T130148Z-cloudformation-s3control-the-s3control-accountid-host-prefix-is.md describe the same root cause for other checks under this heading; neither carries these two checks' replay keys.

Cause 2 of 2: a CREATE_COMPLETE stack containing AWS::S3::StorageLens and AWS::S3::StorageLensGroup returns Outputs entries that carry an OutputKey but NO OutputValue.
Failing check id: cloudformation__s3control.deploy-s3-storage-lens-and-group-lifecycle.
AWS: CloudFormation's DescribeStacks returns, for every declared Output of a stack in CREATE_COMPLETE, an Output structure carrying both OutputKey and OutputValue (Smithy com.amazonaws.cloudformation#Output: members OutputKey, OutputValue, Description, ExportName — none @required, but a successfully created stack never reports an output key with no value, because an attribute that cannot be resolved fails the stack instead). The template's four outputs are {"Ref": <StorageLens>} (the configuration id), Fn::GetAtt [<StorageLens>, "StorageLensConfiguration.StorageLensArn"], {"Ref": <StorageLensGroup>} (the group name) and Fn::GetAtt [<StorageLensGroup>, "StorageLensGroupArn"]; the two ARNs have the form arn:<partition>:s3:<region>:<account-id>:storage-lens/<config id> and arn:<partition>:s3:<region>:<account-id>:storage-lens-group/<group name> — 'arn:', ':s3:', ':storage-lens/' and ':storage-lens-group/' are the fixed text, partition/region/account-id/id/name come from the stack and the caller (and the same ARNs are what s3control ListStorageLensConfigurations / GetStorageLensConfiguration report).
Emulator: the stack reports CREATE_COMPLETE, but at least one of its Outputs entries has no OutputValue member, so any client reading the outputs as a key->value map crashes: KeyError: 'OutputValue' from {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}. The resources are claimed created while their Ref/GetAtt attributes are unresolved.
Why: any client that templates a Storage Lens configuration or group and consumes its id or ARN downstream (tagging it, passing it to another stack, comparing it to s3control's own record) crashes or sees a missing value, and CloudFormation's contract that a complete stack's outputs are fully resolved is broken. The same shape of defect was filed for AWS::S3::AccessPoint's Alias attribute (Cause 2 of open 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md) and has evidently been fixed for that resource type; it remains for the Storage Lens resource types.
Fix: the CloudFormation resource providers for AWS::S3::StorageLens and AWS::S3::StorageLensGroup must resolve their Ref (config id / group name) and GetAtt attributes (StorageLensConfiguration.StorageLensArn, StorageLensGroupArn) at create time, and the DescribeStacks output serializer must never emit an Output without OutputValue — an unresolvable attribute is a stack failure, not a half-populated Output.

Traces: the three failing check ids above (also in trace_ids).

## Evidence
Behavioral suite: 4/88 passed. cloudformation__s3control 0/7; these three checks are reported unowned.

Cause 1 — two checks, identical pre-request failure:
  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve -> refuse(...)
    File "egress.py", line 317, in refuse -> raise EgressRefused(...)
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on
  Failing call (both checks): s3c.get_multi_region_access_point(AccountId=<account>, Name=<mrap name>), reached only after the CloudFormation assertions passed (CREATE_COMPLETE with resolved outputs in the lifecycle check; ROLLBACK_COMPLETE with handler reason "Invalid request provided: The specified bucket does not exist."/InvalidRequest in the rejection check).
  Expected: the request reaches '<12-digit account id>.<authority>' and answers 200 with MultiRegionAccessPointReport (Name, Alias, Status 'READY', CreatedAt, Regions), or the modeled refusal NoSuchMultiRegionAccessPoint / "The specified Multi-Region Access Point does not exist."
  Actual: no HTTP status, no error code, no body — the address is refused.

Cause 2 — one check, crash while reading a CREATE_COMPLETE stack's outputs:
  check_cloudformation__s3control_deploy_s3_storage_lens_and_group_lifecycle.py, line 222: outputs = stack_outputs(cf, stack_id)
  line 127: return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
  KeyError: 'OutputValue'
  The stack asserted CREATE_COMPLETE immediately before this, and declares Outputs SLRef={"Ref":"SL"}, SLArn={"Fn::GetAtt":["SL","StorageLensConfiguration.StorageLensArn"]}, SLGRef={"Ref":"SLG"}, SLGArn={"Fn::GetAtt":["SLG","StorageLensGroupArn"]}.
  Expected: every declared Output comes back with both OutputKey and OutputValue — SLRef = the configuration id, SLGRef = the group name, SLArn = arn:<partition>:s3:<region>:<account-id>:storage-lens/<config id>, SLGArn = arn:<partition>:s3:<region>:<account-id>:storage-lens-group/<group name> (the same ARNs s3control ListStorageLensConfigurations/ListStorageLensGroups report).
  Actual: an Outputs entry with an OutputKey and no OutputValue at all.

## Steps to Reproduce
Cause 1:
1. Boot the emulator; deploy a stack with an AWS::S3::Bucket, an AWS::S3::MultiRegionAccessPoint whose Regions entry names that bucket, and an AWS::S3::MultiRegionAccessPointPolicy; wait for CREATE_COMPLETE.
2. Call s3control.get_multi_region_access_point(AccountId=<the caller's 12-digit account id>, Name=<the MRAP name>).
3. Observe botocore addresses '<account id>.<endpoint authority>' per @endpoint(hostPrefix "{AccountId}.") and the request is never delivered (egress refused / no address served). Same for get_multi_region_access_point_policy and get_multi_region_access_point_policy_status, and for a name the account does not hold (which must answer NoSuchMultiRegionAccessPoint "The specified Multi-Region Access Point does not exist.").
4. After the fix the host-prefixed request must route to the s3control handlers and answer the modeled body.

Cause 2:
1. Deploy a stack whose Resources are an AWS::S3::StorageLens (StorageLensConfiguration with Id, IsEnabled true, AccountLevel.BucketLevel {}) and an AWS::S3::StorageLensGroup (Name, Filter.MatchAnyPrefix), with Outputs {"SLRef": {"Value": {"Ref": "SL"}}, "SLArn": {"Value": {"Fn::GetAtt": ["SL", "StorageLensConfiguration.StorageLensArn"]}}, "SLGRef": {"Value": {"Ref": "SLG"}}, "SLGArn": {"Value": {"Fn::GetAtt": ["SLG", "StorageLensGroupArn"]}}}; wait for CREATE_COMPLETE.
2. Call describe_stacks(StackName=<stack id>) and build {o["OutputKey"]: o["OutputValue"] for o in Stacks[0]["Outputs"]}.
3. Observe KeyError: 'OutputValue' — an output entry carries a key and no value.
4. After the fix every Output of the complete stack must carry an OutputValue: the config id, the group name, and the two storage-lens ARNs as s3control itself reports them.

Finally re-replay every check id listed in trace_ids.
