Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent__iam.create-knowledge-base-role-the-caller-may-not-pass-rejected bedrock-agent__iam.create-knowledge-base-client-token-replay-returns-the-first-base-and-keeps-its-role
Issue-Key: bedrock-agent__iam.create-knowledge-base-role-the-caller-may-not-pass-rejected|_refusal#26|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: bedrock-agent__iam.create-knowledge-base-client-token-replay-returns-the-first-base-and-keeps-its-role|run#37|AssertionError|assert fresh == expected, f"a tokenless create of the same name: expected {expected!r}, got {fresh!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.bedrockagent#AmazonBedrockAgentBuildTimeLambda com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# bedrock-agent CreateKnowledgeBase: no iam:PassRole check on roleArn, and the name-conflict message is reworded

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKnowledgeBase

## Description
Cause 1 of 2: CreateKnowledgeBase accepts a roleArn the caller holds no iam:PassRole for.
AWS: recorded behavior only — PassRole is not expressed in the Smithy model. Handing a service role to Bedrock Agent requires iam:PassRole on that role (https://docs.aws.amazon.com/bedrock/latest/userguide/kb-permissions.html); without it the create is refused with AccessDeniedException whose message names the caller, iam:PassRole and the role ARN from the request.
Emulator: the create is served; the replay shows a 200 carrying knowledgeBaseId, knowledgeBaseArn, the roleArn that could not be passed and status CREATING.
Why: a caller that must not be able to lend that role still creates a knowledge base that runs as it, so a privilege-escalation path AWS closes is open here.
Fix: the CreateKnowledgeBase handler's authorization step, before the knowledge base is recorded in state.
Traces: bedrock-agent__iam.create-knowledge-base-role-the-caller-may-not-pass-rejected.

Cause 2 of 2: the duplicate-name refusal is worded differently from AWS's.
AWS: a second CreateKnowledgeBase with a name already in use, and no client token to replay, is refused with ConflictException whose message is 'KnowledgeBase with name <name> already exists.' — fixed text around the requested name.
Emulator: ConflictException with "Couldn't perform CreateKnowledgeBase operation. A knowledge base with the name <name> already exists. Specify a different name and retry your request."
Why: clients and tests that match on the conflict text (the AWS CLI and SDK retry wrappers echo it) do not recognise the refusal.
Fix: the CreateKnowledgeBase handler's conflict path / its error message template.
Traces: bedrock-agent__iam.create-knowledge-base-client-token-replay-returns-the-first-base-and-keeps-its-role.

## Evidence
Cause 1 — expected a refusal; actual: "expected a refusal, but the call succeeded: {'knowledgeBaseId': ..., 'roleArn': 'arn:aws:iam::<account>:role/<role the caller cannot pass>', 'status': 'CREATING'}".
Cause 2 — expected ('error', 'ConflictException', 'KnowledgeBase with name <name> already exists.'); got ('error', 'ConflictException', "Couldn't perform CreateKnowledgeBase operation. A knowledge base with the name <name> already exists. Specify a different name and retry your request.").

## Steps to Reproduce
Cause 1: create a role trusting bedrock.amazonaws.com; as a principal WITHOUT iam:PassRole on it, call CreateKnowledgeBase with that roleArn — it is accepted.
Cause 2: call CreateKnowledgeBase twice with the same name and no clientToken — the second refusal's ConflictException message does not match AWS's wording.
