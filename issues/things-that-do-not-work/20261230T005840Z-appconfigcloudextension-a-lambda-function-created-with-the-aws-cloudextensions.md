Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected appconfigcloudextension.get-flag-context-size-bounds-rejected
Issue-Shape-Id: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Key: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected|_create_function#43|AssertionError|assert time.monotonic() < deadline, "function stayed Pending"
Issue-Key: appconfigcloudextension.get-flag-context-size-bounds-rejected|_create_function#40|AssertionError|assert time.monotonic() < deadline, "function stayed Pending"
Issue-Finder-Service: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Trace-Services: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Commit: 5d738b50aa72f332e4b91a14e148d839fa92f9fb

# A Lambda function created with the aws-cloudextensions layer never leaves State 'Pending', so the cloud-extension relay cannot be invoked

> _Note: this issue was identified against the code base at commit `5d738b50aa72f332e4b91a14e148d839fa92f9fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFunctionConfiguration

## Description
Cause 1 of 1: a function CreateFunction accepted stays in State 'Pending' for the whole activation budget, so no request is ever relayed to the AppConfig cloud extension.

AWS: Smithy (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model): CreateFunction answers 201 with the function configuration whose `State` is one of Pending | Active | Inactive | Failed, and GetFunctionConfiguration reports the current state; AWS documents a zip-package function as briefly Pending while the package and its layers are provisioned and then Active, which is why the SDKs ship the `function_active_v2` waiter for it. Recorded behavior: a 1 KB zip relay function with Runtime python3.13, Architectures [x86_64], one layer (the aws-cloudextensions lambda layer resolved from the SSM public parameter /aws/service/aws-cloudextensions/lambda-layer-x86_64), Timeout 60-120 and MemorySize 256 reaches State 'Active' well inside the waiter's budget, and is then invoked.

Emulator: GetFunctionConfiguration keeps answering State 'Pending' for the whole activation budget the check allows (up to 180 s of polling at 2 s intervals), never reporting 'Active' and never reporting 'Failed' either — so there is no refusal to read and no reason surfaced. Two checks of this service die at that poll with 'function stayed Pending'. Note the emulator DOES activate the same shape of function for the other checks of this service, which wait on it through the botocore `function_active_v2` waiter: so the state machine is not permanently stuck, it is the time to reach Active that exceeds the budget — the transition is far slower than AWS's, and slow enough to be indistinguishable from stuck for a client.

Why: a client that follows the documented pattern — create the function, wait for Active, then invoke — blocks. Any waiter with a bounded budget (the SDK's own `function_active_v2` default, a CI step, an IaC deploy) times out and the deployment is reported failed for a function that was accepted, while the state reported gives no indication of progress or failure. Here it makes two whole behavioral surfaces of the AppConfig cloud extension (the identifier-length bounds of GetConfiguration and the context-size bounds of GetFlag) unreachable: neither check ever issues the request it is about.

Fix: the Lambda emulator's function lifecycle — the Pending -> Active transition applied after CreateFunction for a zip-package function with layers, in the lambda service's function state. A function whose package and layers are already resolvable should reach Active promptly and deterministically rather than after a long or load-dependent delay, and a function that cannot be provisioned should reach 'Failed' with a StateReason/StateReasonCode rather than remaining 'Pending'.

Traces: appconfigcloudextension.get-configuration-identifier-length-bounds-rejected and appconfigcloudextension.get-flag-context-size-bounds-rejected, both failing at the activation poll in their `_create_function` helper, immediately after a CreateFunction that returned a well-formed function ARN.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: appconfigcloudextension 8/17 passed (47%), 9 failed. Two of the nine fail identically:

  [mismatch] appconfigcloudextension.get-configuration-identifier-length-bounds-rejected
    File "check_...get_configuration_identifier_length_bounds_rejected.py", line 315, in run
      _create_function(ctx, lam, role, role_arn, layer_arn, stem)
    File "...", line 173, in _create_function
      assert time.monotonic() < deadline, "function stayed Pending"
    AssertionError: function stayed Pending

  [mismatch] appconfigcloudextension.get-flag-context-size-bounds-rejected
    File "check_...get_flag_context_size_bounds_rejected.py", line 315, in run
      _create_function(ctx, lam, role, role_arn, layer_arn, stem)
    File "...", line 167, in _create_function
      assert time.monotonic() < deadline, "function stayed Pending"
    AssertionError: function stayed Pending

The polling loop both die in:
  deadline = time.monotonic() + min(180.0, ctx.time_left() - 60)
  while True:
      conf = lam.get_function_configuration(FunctionName=name)
      if conf["State"] == "Active":
          return
      assert conf["State"] == "Pending", f"function reached {conf['State']!r}: {conf!r}"
      assert time.monotonic() < deadline, "function stayed Pending"
      time.sleep(2)
The second assertion is the one that fires, so every read in the window returned State 'Pending' — never 'Failed', never 'Inactive'.

The accepted CreateFunction immediately before it:
  lam.create_function(FunctionName=<name>, Runtime="python3.13", Architectures=["x86_64"],
                      Handler="relay.handler", Role=<role arn>, Code={"ZipFile": <~1 KB zip>},
                      Layers=[<arn from ssm /aws/service/aws-cloudextensions/lambda-layer-x86_64>],
                      Timeout=120, MemorySize=256,
                      Environment={"Variables": {"AWS_CLOUDEXTENSIONS_PROFILE": <profile>}},
                      Tags={...})
returned a FunctionArn matching arn:aws[a-z-]*:lambda:<region>:<account>:function:<name>, so the create itself was accepted and well-formed.

Contrast within the same suite run: the other appconfigcloudextension checks create a function of the same runtime, architecture, layer, memory and environment and wait with
  lam.get_waiter("function_active_v2").wait(FunctionName=name, WaiterConfig={"Delay": 2, "MaxAttempts": 90})
and do reach Active and invoke successfully — so the transition does happen, but not inside the 180 s these two checks allow. Both of these checks had already completed their AppConfig setup (application, environment, configuration profile, hosted version, a 0-minute deployment strategy and a deployment that reached COMPLETE), the IAM role, and the Cloud Extensions profile and entry, and the function create was their next step.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Read the public layer parameter: ssm GetParameter Name='/aws/service/aws-cloudextensions/lambda-layer-x86_64' -> a lambda layer ARN.
3. Create an IAM role Lambda can assume, with a policy allowing cloudextensions:SyncState, appconfig:StartConfigurationSession/GetLatestConfiguration and the function's log-group writes.
4. lambda CreateFunction with Runtime 'python3.13', Architectures ['x86_64'], Handler 'relay.handler', that role, Code.ZipFile holding a small single-module zip, Layers [the layer ARN from step 2], Timeout 120, MemorySize 256 and Environment AWS_CLOUDEXTENSIONS_PROFILE=<a Cloud Extensions profile id>. Observe 201 with a well-formed FunctionArn.
5. Poll lambda GetFunctionConfiguration on that name every 2 s for 180 s.
6. Observe State stays 'Pending' for the whole window — it never becomes 'Active' and never becomes 'Failed' with a StateReason — so an Invoke-after-Active flow (and the SDK's function_active_v2 waiter with a bounded budget) never proceeds.
