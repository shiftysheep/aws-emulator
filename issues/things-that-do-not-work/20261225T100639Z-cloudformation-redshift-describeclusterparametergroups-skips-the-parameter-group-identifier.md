Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__redshift.deploy-redshift-clusterparametergroup-invalid-name-rejected
Issue-Key: redshift|DescribeClusterParameterGroups|ClusterParameterGroupNotFound
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 676163814462287201c06122e3ca2bde8861b6b4

# cloudformation__redshift: DescribeClusterParameterGroups skips the parameter-group identifier syntax check and answers 404 ClusterParameterGroupNotFound instead of 400 InvalidParameterValue

> _Note: this issue was identified against the code base at commit `676163814462287201c06122e3ca2bde8861b6b4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterParameterGroups

## Description
Cause 1 of 1: Redshift validates the *syntax* of a parameter-group identifier before it looks the group up, so a name that can never name a group is refused as a malformed parameter rather than reported as a missing resource. The emulator skips that check and goes straight to the lookup. Failing check id: cloudformation__redshift.deploy-redshift-clusterparametergroup-invalid-name-rejected.

AWS: DescribeClusterParameterGroups(ParameterGroupName=<name>) where <name> is not a legal Redshift identifier (it contains upper-case letters and underscores here) is refused with HTTP 400, error code InvalidParameterValue, message "The parameter DBParameterGroupName is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." That message is entirely FIXED text — the member name DBParameterGroupName is part of the template and no part of it is interpolated from the request. Smithy (com-amazonaws-redshift-redshiftserviceversion20121201): DescribeClusterParameterGroups input ParameterGroupName -> String, no @pattern, modelled errors are only ClusterParameterGroupNotFoundFault (awsQueryError code ClusterParameterGroupNotFound, httpError 404) and InvalidTagFault (400); InvalidParameterValue is a service-common refusal the model does not enumerate, so the code/status/message above are recorded behavior only. The identifier rule itself is the documented Redshift naming rule for parameter groups and the same rule the emulator ALREADY enforces on the create path: in this very check the CloudFormation AWS::Redshift::ClusterParameterGroup carrying the same bad name did roll the stack back to ROLLBACK_COMPLETE with the expected GeneralServiceException handler reason quoting that exact sentence. Only the read path is missing it.

Emulator: answers the refusal of a syntactically impossible name as a lookup miss — error code ClusterParameterGroupNotFound with message "ClusterParameterGroup <name> not found." (the name is echoed from the request), carried on the modelled 404 for that fault, instead of 400 InvalidParameterValue with the fixed identifier sentence.

Why: a client cannot distinguish "you sent me a name that is not spellable" from "that group does not exist yet". Code that retries or creates-on-NotFound will loop on an input it must instead reject, and error handling keyed on InvalidParameterValue for malformed input (the branch validation libraries and CloudFormation-adjacent tooling use) never fires. It also makes the service self-inconsistent: the create path rejects the name, the read path says it is merely absent.

Fix: the DescribeClusterParameterGroups handler's input validation — apply the parameter-group identifier syntax check (begins with a letter; only ASCII letters, digits and hyphens; no trailing hyphen; no two consecutive hyphens) BEFORE the state lookup, and emit 400 InvalidParameterValue with AWS's fixed message when it fails. The same check already exists behind CreateClusterParameterGroup; it should be shared rather than duplicated, and it belongs on every operation that takes a ParameterGroupName.

Note: open issue 20261217T060837Z-redshift-cluster-operations-skip-the-clusteridentifier-length-check.md describes the same shape of defect (identifier validation skipped, 404 NotFound returned where AWS returns 400 InvalidParameterValue) for ClusterIdentifier on cluster operations. It does not cover this operation or this identifier class, so this is filed separately; a fixer may want to land both through one shared validator.

Traces: cloudformation__redshift.deploy-redshift-clusterparametergroup-invalid-name-rejected (mismatch).

## Evidence
Failing check cloudformation__redshift.deploy-redshift-clusterparametergroup-invalid-name-rejected, assertion at check_cloudformation__redshift_deploy_redshift_clusterparametergroup_invalid_name_rejected.py:141 -> :85:

AssertionError: expected ('InvalidParameterValue', 'The parameter DBParameterGroupName is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.'), got ('ClusterParameterGroupNotFound', 'ClusterParameterGroup Sim2Real_Invalid_Name not found.')

Expected (AWS): HTTP 400, Code=InvalidParameterValue, Message = the fixed sentence above (no request-derived values).
Actual (emulator): Code=ClusterParameterGroupNotFound (modelled httpError 404), Message="ClusterParameterGroup <requested name> not found." — the requested name is the only variable part.

Corroborating, from the same check: the CloudFormation half PASSED — the stack carrying AWS::Redshift::ClusterParameterGroup with the identical bad name reached ROLLBACK_COMPLETE and its ParamGroup CREATE_FAILED reason was the expected 'Resource handler returned message: "<identifier sentence> (Service: Redshift, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: ..., HandlerErrorCode: GeneralServiceException)'. So the emulator already knows the rule and the 400 status on the create path and only omits it on the describe path.

Smithy for DescribeClusterParameterGroups lists ClusterParameterGroupNotFoundFault at httpError 404 / awsQueryError ClusterParameterGroupNotFound and InvalidTagFault at 400; InvalidParameterValue is a service-common refusal, so its status/code/message are taken from the recorded response.

## Steps to Reproduce
1. Boot the emulator and point a botocore/boto3 redshift client at it.
2. Call DescribeClusterParameterGroups with a ParameterGroupName that is not a legal Redshift identifier, e.g. one holding upper-case letters and underscores: rs.describe_cluster_parameter_groups(ParameterGroupName='Sim2Real_Invalid_Name').
3. Observe the refusal: the emulator raises ClientError with Error.Code='ClusterParameterGroupNotFound' and Error.Message='ClusterParameterGroup Sim2Real_Invalid_Name not found.' on HTTP 404.
4. AWS instead refuses with HTTP 400, Error.Code='InvalidParameterValue' and Error.Message='The parameter DBParameterGroupName is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.'
5. Contrast with the create path, which already enforces the rule: deploy a CloudFormation stack whose AWS::Redshift::ClusterParameterGroup sets ParameterGroupName to the same bad value and note it rolls back with that identifier sentence in the CREATE_FAILED reason.
6. Re-replay cloudformation__redshift.deploy-redshift-clusterparametergroup-invalid-name-rejected to confirm.
