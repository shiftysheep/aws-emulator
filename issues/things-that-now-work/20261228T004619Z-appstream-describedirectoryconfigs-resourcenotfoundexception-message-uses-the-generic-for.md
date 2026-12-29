Issue-Source: trace-sweep-divergence
Issue-Trace: appstream-directory-config-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appstream-directory-config-lifecycle
Issue-Shape-Id: com.amazonaws.appstream#PhotonAdminProxyService
Issue-Key: appstream|DescribeDirectoryConfigs|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.appstream#PhotonAdminProxyService
Issue-Trace-Services: com.amazonaws.appstream#PhotonAdminProxyService
Issue-Commit: 41c94181b64dfd358b039ff25f0eae7dd0de6b18

# appstream: DescribeDirectoryConfigs ResourceNotFoundException message uses the generic "for account" template instead of AWS's directory-config sentence

> _Note: this issue was identified against the code base at commit `41c94181b64dfd358b039ff25f0eae7dd0de6b18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDirectoryConfigs

## Description
One net-new root cause in the AppStream Directory Config read path.

Cause 1 of 1: DescribeDirectoryConfigs refuses an unknown directory name with the service's SHARED not-found sentence rather than the sentence AWS words for a Directory Config object.

AWS: Smithy (services/service-com-amazonaws-appstream-photonadminproxyservice/smithy-model/com-amazonaws-appstream-photonadminproxyservice.json): DescribeDirectoryConfigs{DirectoryNames -> DirectoryNameList, MaxResults, NextToken} -> {DirectoryConfigs, NextToken}, sole modeled error ResourceNotFoundException (errorKind client, httpError 404, doc "The specified resource was not found."). The operation's own doc states it "Retrieves a list that describes one or more specified Directory Config objects ... if the names for these objects are provided", so a supplied name that addresses no stored Directory Config is a not-found refusal. The message AWS emits for THIS resource kind is, per the recording, "Directory config with directory name <directoryName> was not found." — the fixed text is "Directory config with directory name " ... " was not found."; the only variable part is <directoryName>, taken verbatim from the request's DirectoryNames entry that matched nothing. Note that this sentence names NO account and uses the "was not found" verb, unlike the stack-shaped sentence "The stack <name> for account <account> does not exist." that the same service emits for DescribeStacks. The wire status (400 on both sides in this corpus) and the error code ResourceNotFoundException already agree; only the message diverges.

Emulator: the handler answers the correct code but builds the message from the service-wide helper crate::state::resource_not_found_message(crate::state::DIRECTORY_CONFIG_KIND, directory_name), which renders the generic template "The <kind> <name> for account <account> does not exist." For this operation that produces "The directory config <directoryName> for account <accountId> does not exist." — different fixed text, a different verb, a different word order, and an extra interpolated account id AWS never includes here.

Why: an error message is part of the contract. A client, runbook or test suite that matches AWS's sentence (or parses the directory name out of it, or surfaces it to an operator) sees text real AppStream never emits, so a lookup-miss path that passes against AWS fails here. The generic form also leaks an account id into a message that has no account field, and because the template is shared, every resource kind routed through the helper inherits the same wrong shape — so this is a renderer/per-kind-wording defect, not a one-off typo.

Fix: the DescribeDirectoryConfigs handler's not-found refusal in services/service-com-amazonaws-appstream-photonadminproxyservice — give the Directory Config kind its own message form instead of the shared "for account" template (either a kind-specific branch in the shared helper in src/state.rs or a per-operation message at the raise site), keeping the account-shaped sentence for the resources that really use it.

Prior art: no open issue carries this replay key (the divergence reports owned_by: []). The open issue 20261102T120557Z-appstream-ec2-7-net-new-appstream-root-causes.md covers neighbouring emulator-authored refusal text on the Stack write path (its Cause 4, UpdateStack's parameter-combination sentence) and the shared validation-message renderer (its Cause 5); neither names DescribeDirectoryConfigs or the not-found template, and the open issue 20261226T225228Z-appstream-8-causes-the-seeded-public-base-image.md is about the DescribeImages catalog only.

Traces: appstream-directory-config-lifecycle#task#6.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the booted emulator (emulator_up: true, 150 steps, 134 passed, score 89.3%).

Divergence (verdict: mismatch), fixture appstream-directory-config-lifecycle, step task#6, service appstream, operation DescribeDirectoryConfigs:
  expected_status: 400, actual_status: 400 (status matches)
  error code: ResourceNotFoundException on both sides (not reported as diverging)
  $.Message: value_mismatch
    expected: 'Directory config with directory name sim2real-probe-appstream-dc-a58084db.example.internal was not found.'
    got:      'The directory config sim2real-probe-appstream-dc-a58084db.example.internal for account 000000000000 does not exist.'
  (the directory name shown is the probe name this run generated and is NOT part of the requirement; the account id 000000000000 is an extra interpolation that does not belong in this sentence at all.)

Code: services/service-com-amazonaws-appstream-photonadminproxyservice/src/ops/describe_directory_configs.rs lines 165-185 — for each requested name absent from state.directory_configs it returns ResourceNotFoundException{ message: Some(crate::state::resource_not_found_message(crate::state::DIRECTORY_CONFIG_KIND, directory_name)) }, i.e. the shared "The <kind> <name> for account <account> does not exist." renderer defined in src/state.rs.

Smithy: DescribeDirectoryConfigs errors = [ResourceNotFoundException (client, httpError 404)]; the module's transcribed contract records "ResourceNotFoundException (HTTP 404) — The specified resource was not found." The model fixes the code and class; the sentence itself is grounded in the recording.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the wire fixture appstream-directory-config-lifecycle from trace set simparity-wire-aws-v1 and watch step task#6.
3. That step calls AppStream DescribeDirectoryConfigs with DirectoryNames=[<a directory name no Directory Config exists under>] (the fixture creates and then deletes the config first, so the name is known-absent).
4. Observe HTTP 400 with code ResourceNotFoundException — correct — but Message 'The directory config <name> for account <account> does not exist.' instead of AWS's 'Directory config with directory name <name> was not found.'
5. Compare with the same service's DescribeStacks not-found message to see that the generic account-shaped template is being reused for a resource kind AWS words differently.
