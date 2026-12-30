Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam.create-tags-with-a-key-outside-the-policy-tag-keys-rejected
Issue-Key: ec2__iam|CreateTags|UnauthorizedOperation
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# EC2 CreateTags grant conditioned on ForAllValues:StringEquals aws:TagKeys never matches, so the allowed key is refused

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTags

## Description
Cause 1 of 1: aws:TagKeys is not populated from a CreateTags request (or ForAllValues is not evaluated over it), so an Allow guarded by ForAllValues:StringEquals on aws:TagKeys matches nothing and even a request whose keys are all inside the allowed list is refused.

AWS: recorded behavior only — condition-key population is not expressed in the Smithy model. Per https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/supported-iam-actions-tagging.html, ec2:CreateTags puts every key in the request's Tags into aws:TagKeys; an Allow with ForAllValues:StringEquals aws:TagKeys = [<allowed>] therefore ADMITS a request tagging only <allowed>, and refuses a request containing any other key — whole, so neither tag lands. The refusal is UnauthorizedOperation 'You are not authorized to perform this operation. User: <caller-arn> is not authorized to perform: ec2:CreateTags on resource: <resource-arn> because no identity-based policy allows the ec2:CreateTags action. Go to <console authorization-details link> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <auth-id>. Encoded authorization failure message: <blob>' — the fixed text is that whole frame; the caller ARN, resource ARN, authorization id and encoded blob are per-request values.

Emulator: the request carrying ONLY the allowed key is refused with UnauthorizedOperation ('... because no identity-based policy allows the ec2:CreateTags action ...') for the whole retry window, so the trace never reaches the negative cases. (The open issue 20261217T010516Z-ec2-iam-ec2-unauthorizedoperation-messages-lose-the-per-request-authorization covers the message trailer, not this condition-evaluation defect.)

Why: every tag-key-restricted grant in an account is inert in the permissive direction — the permitted tagging is impossible — so tag-governance policies cannot be modelled at all.

Fix: the EC2 authorization context builder for tagging actions (populate aws:TagKeys from the request) and the ForAllValues set-operator evaluation it feeds.

Traces: ec2__iam.create-tags-with-a-key-outside-the-policy-tag-keys-rejected.

## Evidence
'botocore.exceptions.ClientError: An error occurred (UnauthorizedOperation) when calling the CreateTags operation: You are not authorized to perform this operation. User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: ec2:CreateTags on resource: arn:aws:ec2:<region>:<account>:security-group/<sg-id> because no identity-based policy allows the ec2:CreateTags action. Go to ... authorization id: ...' — raised for the request whose only tag key is the one the condition allows.

## Steps to Reproduce
1. Create a security group and a role whose only grant is ec2:CreateTags on that group's ARN with Condition ForAllValues:StringEquals {aws:TagKeys: [<allowed>]}.
2. As that role, CreateTags on the group with a single tag whose key is <allowed>.
3. Observe UnauthorizedOperation instead of acceptance.
