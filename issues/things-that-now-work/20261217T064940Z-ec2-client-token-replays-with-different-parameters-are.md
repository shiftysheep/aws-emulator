Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-copy-volumes-client-token-replay-and-mismatch
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-copy-volumes-client-token-replay-and-mismatch ec2-network-insights-access-scope-analysis-client-token-replay ec2-network-insights-analysis-client-token-idempotency ec2-secondary-network-client-token-replay
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CopyVolumes|4xx->2xx|$.Response
Issue-Key: ec2|CopyVolumes|4xx->2xx|status
Issue-Key: ec2|StartNetworkInsightsAccessScopeAnalysis|4xx->2xx|$.Response
Issue-Key: ec2|StartNetworkInsightsAccessScopeAnalysis|4xx->2xx|status
Issue-Key: ec2|StartNetworkInsightsAnalysis|4xx->2xx|$.Response
Issue-Key: ec2|StartNetworkInsightsAnalysis|4xx->2xx|status
Issue-Key: ec2|CreateSecondaryNetwork|4xx->2xx|$.Response
Issue-Key: ec2|CreateSecondaryNetwork|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 client-token replays with different parameters are accepted instead of IdempotentParameterMismatch

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyVolumes

## Description
4 causes, one fault: re-sending a ClientToken that was already used, but with different request parameters, is accepted and performs the operation again. EC2 refuses it with HTTP 400 and Error.Code 'IdempotentParameterMismatch'. The emulator answers 200 with a normal success body, so the second call creates or starts a second resource.

Smithy: ClientToken is a modelled input member on each of these operations and the operations declare errors: [] -- the code and wording are recorded behavior only, taken from each fixture's recorded response. The code is 'IdempotentParameterMismatch' in all four; the message differs per operation and is quoted below.

Cause 1 of 4: CopyVolumes. AWS: 400, 'IdempotentParameterMismatch', 'The same idempotency token was used for a request with different input parameters.' (entirely fixed text). Emulator: 200 and a second copy is performed. Traces: ec2-copy-volumes-client-token-replay-and-mismatch#task#7.

Cause 2 of 4: StartNetworkInsightsAccessScopeAnalysis. AWS: 400, 'IdempotentParameterMismatch', 'The request has the same client token as a previous request, but the request parameters are not the same.' (fixed text). Emulator: 200 and a second analysis is started. Traces: ec2-network-insights-access-scope-analysis-client-token-replay#task#4.

Cause 3 of 4: StartNetworkInsightsAnalysis. AWS: 400, 'IdempotentParameterMismatch', same sentence as cause 2. Emulator: 200. Traces: ec2-network-insights-analysis-client-token-idempotency#task#9.

Cause 4 of 4: CreateSecondaryNetwork. AWS: 400, 'IdempotentParameterMismatch', 'Wrong arguments for request with token <client-token>' -- fixed text 'Wrong arguments for request with token ' with the token from the request interpolated (the recording's token value is one run's value, not part of the template). Emulator: 200 and a second network is created. Traces: ec2-secondary-network-client-token-replay#task#3.

Why: idempotency tokens are the mechanism clients use to make a retry safe. Because the emulator neither replays the first result nor refuses the mismatch, a retried-with-edits request silently duplicates work -- a second volume copy, a second reachability analysis, a second secondary network -- and the caller never learns that its token was reused inconsistently. Any client that asserts on the IdempotentParameterMismatch refusal to detect a programming error sees success.

Fix: the client-token bookkeeping in the ec2 crate's state layer plus each of these four handlers -- a token must be recorded with a fingerprint of the request it first served, and a later request bearing the same token must either replay the stored result (identical parameters) or be refused with that operation's IdempotentParameterMismatch message.

Related open issue 20261209T142827Z-ec2-launch-template-client-token-replay-and-post.md owns the same fault for CreateLaunchTemplateVersion and ModifyLaunchTemplate; the replay reports no owner for the four causes above.

## Evidence
Representative (ec2-copy-volumes-client-token-replay-and-mismatch#task#7): expected status 400 with body {'Response': {'Errors': {'Error': {'Code': 'IdempotentParameterMismatch', 'Message': 'The same idempotency token was used for a request with different input parameters.'}}}}; actual status 200 with no $.Response error element at all ('$.Response: missing ... got None'). The three other clusters are identical in shape (status 400->200, $.Response missing) with their own AWS messages quoted in the description.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-copy-volumes-client-token-replay-and-mismatch: step task#6 issues CopyVolumes with a ClientToken; step task#7 re-issues it with different parameters and the same token.
3. Step task#7 answers 200 instead of the recorded 400 / 'IdempotentParameterMismatch'.
4. Repeat for each fixture#step in trace_ids.
