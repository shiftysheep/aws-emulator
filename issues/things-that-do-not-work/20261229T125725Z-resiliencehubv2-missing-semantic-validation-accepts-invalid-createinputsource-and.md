Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehubv2-create-input-source-eks-cluster-arn-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehubv2-create-input-source-eks-cluster-arn-refusals resiliencehubv2-test-parameter-value-length-limit
Issue-Shape-Id: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Key: resiliencehubv2|CreateInputSource|4xx->2xx|$.message
Issue-Key: resiliencehubv2|CreateInputSource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resiliencehubv2|CreateInputSource|4xx->2xx|status
Issue-Key: resiliencehubv2|ListInputSources|2xx->2xx|$.inputSourceSummaries[*]
Issue-Key: resiliencehubv2|CreateTest|4xx->2xx|$.message
Issue-Key: resiliencehubv2|CreateTest|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resiliencehubv2|CreateTest|4xx->2xx|status
Issue-Key: resiliencehubv2|ListTests|2xx->2xx|$.tests[*]
Issue-Key: resiliencehubv2|CreateTest|2xx->4xx|$.test
Issue-Key: resiliencehubv2|CreateTest|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Trace-Services: com.amazonaws.resiliencehubv2#NGRHServiceCore
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# resiliencehubv2 missing semantic validation accepts invalid CreateInputSource and CreateTest requests

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTest

## Description
Two resiliencehubv2 create operations accept a request AWS refuses, return 200, and PERSIST the resource. The accepted resource then appears in the corresponding list operation and, worse, occupies the one-test-per-template slot so the subsequent legitimate create is rejected with 409. Five causes, the first and third being the root defects and the rest their downstream consequences.

Cause 1 of 5: CreateInputSource does not check that the invoker role can reach the referenced EKS cluster.
  AWS: recorded behavior only (the model declares the error but not the condition). When `resourceConfiguration.eks.clusterArn` names an EKS cluster the invoker role has no access to, AWS returns 403 AccessDeniedException with message `The invoker role does not have access to the EKS cluster: <clusterArn>` and the `x-amzn-errortype` header set for the thrown error. Fixed text is `The invoker role does not have access to the EKS cluster: `; the trailing value is the `clusterArn` taken verbatim from the request. Smithy: CreateInputSource errors include AccessDeniedException (errorKind client, httpError 403); ResourceConfiguration.eks -> EksSource, doc "The Amazon EKS configuration for resource discovery".
  Emulator: returns HTTP 200 with no `message` and no `x-amzn-errortype` header, i.e. it creates the input source.
  Why: a client that relies on CreateInputSource failing closed when a cluster is unreachable instead believes discovery is wired up; the 403 is how callers learn to fix the invoker role's trust policy, and it never arrives.
  Fix: the CreateInputSource handler — resolve `eks.clusterArn` against the invoker role's reachable clusters in state and raise AccessDeniedException before writing the input source.
  Traces: resiliencehubv2-create-input-source-eks-cluster-arn-refusals#task#4.

Cause 2 of 5: ListInputSources returns the input source cause 1 should never have created.
  AWS: recorded behavior only. After the refused CreateInputSource, the service has no input source, so ListInputSources returns 200 with an empty `inputSourceSummaries`.
  Emulator: returns 200 with one `inputSourceSummaries` entry describing the inaccessible EKS cluster (inputSourceId, type EKS, eks.clusterArn, eks.namespaces, createdAt).
  Why: state diverges from AWS for every step after the refusal, so any client that enumerates input sources to drive subsequent calls operates on a resource AWS does not have.
  Fix: follows from cause 1 — the handler must not write to state on the refused path; no separate change to ListInputSources is expected.
  Traces: resiliencehubv2-create-input-source-eks-cluster-arn-refusals#task#5.

Cause 3 of 5: CreateTest does not validate the VALUES supplied for a template parameter.
  AWS: recorded behavior only. For the aws-dependency-validation test template, a `dependencies` parameter value that is not a DNS hostname, an IPv4 address or an IPv4 CIDR is refused with 400 ValidationException and message `Invalid dependency value. Must be a valid DNS hostname, IPv4 address, or IPv4 CIDR.` — entirely fixed text, with the error type carried in `x-amzn-errortype`. Smithy: CreateTest errors include ValidationException (httpError 400); CreateTest.parameters -> TestParameters @length ..20, value StringList @length ..10 (the model constrains cardinality and key syntax only, so the per-template value grammar is recorded behavior).
  Emulator: returns HTTP 200 with no `message` and no `x-amzn-errortype` header — it validates parameter KEYS against the template allow-list (crate::state::created_parameter_rejection) but never grades the values, so the test is created.
  Why: a client submitting an unusable dependency value is told the test was configured successfully and only discovers the problem when the test run fails, instead of at configuration time.
  Fix: the CreateTest handler's parameter grading in crate::state::created_parameter_rejection — extend the per-template contract from accepted keys to accepted value grammars.
  Traces: resiliencehubv2-test-parameter-value-length-limit#task#4.

Cause 4 of 5: ListTests returns the test cause 3 should never have created.
  AWS: recorded behavior only. After the refused CreateTest, the service has no test for that template, so ListTests returns 200 with an empty `tests`.
  Emulator: returns 200 with one `tests` entry (testId, testTemplateArn for aws-dependency-validation, testTemplateVersion, serviceArn, totalTestRuns, successfulTestRuns, creationTime).
  Why: as cause 2 — the list no longer reflects what AWS would hold, so downstream enumeration is wrong from this point on.
  Fix: follows from cause 3 — no write on the refused path.
  Traces: resiliencehubv2-test-parameter-value-length-limit#task#5.

Cause 5 of 5: the phantom test consumes the one-test-per-template slot, so the valid CreateTest is refused with 409.
  AWS: recorded behavior only, grounded in the operation's documented rule "Each service has one test per template". Because the earlier create was refused, the slot is free and the follow-up CreateTest with a valid `dependencies` value succeeds with HTTP 200 and returns the full `test` object (actions resolved from the template, creationTime, name, parameters, roleName, serviceArn, successfulTestRuns, testId, testTemplateArn, testTemplateVersion, totalTestRuns).
  Emulator: returns HTTP 409 (ConflictException) with no `test` member, because the invalid test from cause 3 already occupies the template slot. Smithy: CreateTest errors include ConflictException (httpError 409).
  Why: this is the user-visible blast radius — a client is blocked from ever configuring a valid test for that template, and the conflict names a test the client never successfully created.
  Fix: follows from cause 3; the conflict check itself in the CreateTest handler is correct and should not be relaxed.
  Traces: resiliencehubv2-test-parameter-value-length-limit#task#6.

The one open resiliencehubv2 issue (resiliencehubv2 TagResource empty response omits the Content-Length header) is about TagResource response framing and does not cover any of these.

## Evidence
Replay of trace set simparity-wire-aws-v1, resiliencehubv2; 5 of the 12 divergence clusters.

Cause 1 — resiliencehubv2-create-input-source-eks-cluster-arn-refusals#task#4, CreateInputSource:
  status: expected 403, got 200
  $.message: expected 'The invoker role does not have access to the EKS cluster: <clusterArn from the request>', got None
  $headers.x-amzn-errortype: expected present (shaped, not asserted), got None

Cause 2 — resiliencehubv2-create-input-source-eks-cluster-arn-refusals#task#5, ListInputSources, 200/200:
  $.inputSourceSummaries[0]: expected absent, got an entry {inputSourceId, type: 'EKS', eks: {clusterArn: <the refused cluster>, namespaces: [...]}, createdAt}

Cause 3 — resiliencehubv2-test-parameter-value-length-limit#task#4, CreateTest:
  status: expected 400, got 200
  $.message: expected 'Invalid dependency value. Must be a valid DNS hostname, IPv4 address, or IPv4 CIDR.', got None
  $headers.x-amzn-errortype: expected present (shaped, not asserted), got None

Cause 4 — resiliencehubv2-test-parameter-value-length-limit#task#5, ListTests, 200/200:
  $.tests[0]: expected absent, got an entry {testId, testTemplateArn: .../test-template/aws-dependency-validation:rtdep001, testTemplateVersion: '1', serviceArn, totalTestRuns: 0, successfulTestRuns: 0, creationTime}

Cause 5 — resiliencehubv2-test-parameter-value-length-limit#task#6, CreateTest:
  status: expected 200, got 409
  $.test: expected the created test {actions: [aws:ssm:send-command / AWS::EC2::Instance, aws:ecs:task-network-packet-loss / AWS::ECS::Task, aws:eks:pod-network-packet-loss / AWS::EKS::Pod], creationTime, name, parameters {dependencies, duration, region}, roleName, serviceArn, successfulTestRuns: 0, testId, testTemplateArn, testTemplateVersion: '1', totalTestRuns: 0}, got None

Model references: services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/smithy-model/com-amazonaws-resiliencehubv2-ngrhservicecore.json — CreateInputSource errors {AccessDeniedException 403, ConflictException 409, ValidationException 400, ...}, POST /v2/create-input-source; CreateTest errors {AccessDeniedException 403, ConflictException 409, ValidationException 400, ...}, POST /v2/create-test; TestParameters @length ..20 with StringList values @length ..10.
Handler locations: services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/src/ops/create_test.rs (its header documents the grading order at lines 7-20, delegating parameter grading to crate::state::created_parameter_rejection) and the sibling create_input_source.rs; state in src/state.rs.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() against trace set simparity-wire-aws-v1.
2. Causes 1-2: replay fixture resiliencehubv2-create-input-source-eks-cluster-arn-refusals in order. At task#4, POST /v2/create-input-source with resourceConfiguration.eks.clusterArn naming an EKS cluster the invoker role cannot reach — expect 403 AccessDeniedException with the 'invoker role does not have access to the EKS cluster: <clusterArn>' message; the emulator answers 200. Then at task#5 call ListInputSources for the same serviceArn — expect an empty inputSourceSummaries; the emulator lists the input source it should not have created.
3. Causes 3-5: replay fixture resiliencehubv2-test-parameter-value-length-limit in order. At task#4, POST /v2/create-test against testTemplateArn arn:aws:resiliencehub:<region>:aws:test-template/aws-dependency-validation:rtdep001 with a parameters.dependencies value that is not a DNS hostname / IPv4 address / IPv4 CIDR — expect 400 ValidationException with the 'Invalid dependency value...' message; the emulator answers 200. At task#5 call ListTests for the same serviceArn — expect an empty tests list; the emulator lists the phantom test. At task#6 repeat CreateTest for the SAME template with a valid dependencies value (e.g. a DNS hostname) — expect 200 with the full test object; the emulator answers 409 ConflictException because the phantom test from task#4 holds the template's one-test-per-service slot.
