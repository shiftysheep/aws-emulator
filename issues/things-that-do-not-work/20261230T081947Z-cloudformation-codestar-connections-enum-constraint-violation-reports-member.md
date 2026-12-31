Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-invalid-provider-type-rejected
Issue-Key: cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-invalid-provider-type-rejected|run#19|AssertionError|assert got_error == _REJECTED, f"CREATE_FAILED reason: expected {_REJECTED!r}, got {got_error!r}"
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: 1f05377f5f2db1979655f3bdc4ba3efff299d481

# cloudformation__codestar-connections: enum constraint violation reports "Member must satisfy enum value set" instead of AWS's "Member must be one of", so the CREATE_FAILED reason for an invalid ProviderType diverges

> _Note: this issue was identified against the code base at commit `1f05377f5f2db1979655f3bdc4ba3efff299d481`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnection

## Description
Cause 1 of 1: when CreateConnection is called with a ProviderType outside the modeled enum, the emulator refuses it with the correct status and the correct error class but words the constraint sentence with the generic Smithy phrasing instead of AWS's. Because CloudFormation surfaces the service's message verbatim inside the resource's CREATE_FAILED ResourceStatusReason, the divergence propagates to the stack event a client reads.

AWS: CreateConnection.ProviderType targets the enum ProviderType (Smithy: values Bitbucket, GitHub, GitHubEnterpriseServer, GitLab, GitLabSelfManaged). A value outside that set is refused with HTTP 400 and the standard AWS constraint-violation message; the recording shows it wrapped by CloudFormation as handler error code 'GeneralServiceException' with the reason '1 validation error detected: Value '<submitted value>' at 'providerType' failed to satisfy constraint: Member must be one of: [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket] (Service: CodeStarConnections, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)'. Fixed text: '1 validation error detected: Value ', ' at ', ' failed to satisfy constraint: Member must be one of: ', and the bracketed value list. Variable parts: the rejected value and the member path, taken from the request, plus the per-run request id and attempt count (not part of the requirement).

Emulator: same HTTP 400, same handler error code 'GeneralServiceException', same '1 validation error detected: Value ... at 'providerType' failed to satisfy constraint: ' prefix and the same bracketed value list, but the constraint clause reads 'Member must satisfy enum value set: [...]' — the generic model-validation phrasing — where AWS writes 'Member must be one of: [...]'.

Why: a client or deployment pipeline that matches the documented constraint text (to tell an invalid-enum rejection apart from other 400s, or to surface a readable reason from a failed stack) cannot match the reason string; CloudFormation consumers see a CREATE_FAILED reason real AWS never produces.

Fix: the input-validation / constraint-violation message formatter the codestar-connections CreateConnection handler uses for enum members — emit 'Member must be one of: [<values>]' for an @enum violation. Status, error classification and value list are already correct; only that clause changes. The same formatter governs every other enum member of this service, so fixing it there fixes the class.

Traces: cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-invalid-provider-type-rejected.

## Evidence
Behavioral suite replay (emulator up, 32/48 passed).

[mismatch] cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-invalid-provider-type-rejected — assertion 'CREATE_FAILED reason: expected ..., got ...':
  expected: ("1 validation error detected: Value 'NotARealProvider' at 'providerType' failed to satisfy constraint: Member must be one of: [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket] (Service: CodeStarConnections, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", 'GeneralServiceException')
  got:      ("1 validation error detected: Value 'NotARealProvider' at 'providerType' failed to satisfy constraint: Member must satisfy enum value set: [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket] (Service: CodeStarConnections, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", 'GeneralServiceException')

Diverging fixed text: 'Member must be one of:' (AWS) vs 'Member must satisfy enum value set:' (emulator). The handler error code ('GeneralServiceException'), the HTTP status (400), the member path ('providerType'), the rejected value and the bracketed enum list all match; 'NotARealProvider' is the request's value and Request ID / SDK Attempt Count are per-run values, normalized by the check and not claimed as defects.

Model references used: Smithy CreateConnection.ProviderType -> enum com.amazonaws.codestarconnections#ProviderType with values [Bitbucket, GitHub, GitHubEnterpriseServer, GitLab, GitLabSelfManaged].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. CreateStack with a template containing an AWS::CodeStarConnections::Connection whose ProviderType is a value outside the modeled enum (e.g. 'NotARealProvider').
3. Wait for the stack to reach a terminal status; it must be CREATE_FAILED / ROLLBACK_COMPLETE.
4. Read the failing resource's ResourceStatusReason from DescribeStackEvents and parse out the handler message and HandlerErrorCode.
5. The message's constraint clause must read "Member must be one of: [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket]"; the emulator writes "Member must satisfy enum value set: [...]".
6. Equivalently, call CreateConnection(ConnectionName=<name>, ProviderType='NotARealProvider') directly and inspect the 400 response's Message.
