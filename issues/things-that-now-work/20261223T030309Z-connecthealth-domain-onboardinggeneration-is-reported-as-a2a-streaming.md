Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-domain-lifecycle
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-domain-lifecycle
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|CreateDomain|2xx->2xx|$.onboardingGeneration
Issue-Key: connecthealth|GetDomain|2xx->2xx|$.onboardingGeneration
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: e51973f6393744cc45ce40b82ee8d92ed8fa9d99

# connecthealth: domain onboardingGeneration is reported as A2A_STREAMING instead of the recorded LEGACY on create and read

> _Note: this issue was identified against the code base at commit `e51973f6393744cc45ce40b82ee8d92ed8fa9d99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
2 causes, one root fault: the provisioning-generation discriminator this service stamps on a Domain record is the wrong value, so every response that projects it diverges from the recorded endpoint. The two causes below are the two operations that project the member; both must be closed before submitting.

Cause 1 of 2 - CreateDomain (fixture connecthealth-domain-lifecycle, step setup#1).
AWS: recorded behavior only - no shape in this service's Smithy model declares an `onboardingGeneration` member (smithy_query(query="shape", shape="CreateDomainOutput,GetDomainOutput") lists `domainId`, `arn`, `name`, `kmsKeyArn`, `encryptionContext`, `status`, `webAppUrl`, `webAppConfiguration`, `createdAt` and - for GetDomain - `tags`, and nothing else). The recorded 201 for CreateDomain (POST /domain, status 201 per the model's http binding) nevertheless carries a top-level `onboardingGeneration`, and its recorded value is the string `LEGACY`. No input member of CreateDomain selects a generation, so the value is the endpoint's own choice for a newly created domain and is a constant of the service, not a function of the request.
Emulator: answers 201 with the correct shape but `$.onboardingGeneration` = `A2A_STREAMING`.
Why: `onboardingGeneration` is the discriminator a client branches on to decide which provisioning path a domain uses. A client reading the emulator sees every freshly created domain as a current-generation (streaming-onboarded) domain and takes the wrong provisioning branch - e.g. it will skip the legacy onboarding/setup flow that a real `LEGACY` domain requires, and any assertion or conditional on the value inverts.
Fix: the value the CreateDomain handler stamps on the stored record, i.e. the single named constant in this service's state (the `OnboardingGeneration` enum and its `ONBOARDED` constant), not the serializer - the member is serialized correctly, only its value is wrong. Keeping it a single named constant is right; the constant's wire string is what disagrees with the recording.
Traces: connecthealth-domain-lifecycle#setup#1 (expected `LEGACY`, got `A2A_STREAMING`; both sides status 201).

Cause 2 of 2 - GetDomain (fixture connecthealth-domain-lifecycle, step task#2).
AWS: recorded behavior only, same member. The recorded 200 for GetDomain (GET /domain/{domainId}) reports the SAME generation the create reported for that domain - `LEGACY` - because the generation is a property of the domain fixed at creation and read back, not recomputed per read.
Emulator: answers 200 with `$.onboardingGeneration` = `A2A_STREAMING`, i.e. it reads back the same wrong constant the create stamped.
Why: a client that re-reads a domain to confirm its provisioning path gets the same inverted discriminator, so the error is not confined to the create response and survives any read-after-write check.
Fix: the same stored value, read back through the shared domain projection that both responses use - once the stamped value is corrected, the read follows. Do not special-case GetDomain: the create answer and every later read must report one domain's generation identically.
Traces: connecthealth-domain-lifecycle#task#2 (expected `LEGACY`, got `A2A_STREAMING`; both sides status 200).

No open connecthealth issue covers this member: the open issues on this service concern StartPatientInsightsJob/clientToken, the scribe streaming endpoint's TLS/h2 negotiation, and DeleteDomain's error choice for a never-allocated domainId.

## Evidence
Replay of trace set simparity-wire-aws-v1 (142 steps, 139 passed, 3 mismatched).

Cause 1 - fixture connecthealth-domain-lifecycle, step setup#1, operation CreateDomain, verdict mismatch:
  expected_status 201, actual_status 201
  detail: "$.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')"
  All other members of the 201 matched; the divergence is the member's value only.

Cause 2 - fixture connecthealth-domain-lifecycle, step task#2, operation GetDomain, verdict mismatch:
  expected_status 200, actual_status 200
  detail: "$.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')"

Source of the emulated value (file/line citations):
  services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs:362-378 - `pub enum OnboardingGeneration { A2aStreaming }`, `pub const ONBOARDED: Self = Self::A2aStreaming;`, `as_wire() -> "A2A_STREAMING"`.
  services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs:556-570 - `Domain::recorded_identity_members`, the shared projection that writes `accountId` and `onboardingGeneration` for both responses.
  services/service-com-amazonaws-connecthealth-connecthealth/src/ops/create_domain.rs:463 - `onboarding_generation: crate::state::OnboardingGeneration::ONBOARDED` stamped on the new record.
  services/service-com-amazonaws-connecthealth-connecthealth/src/ops/create_domain.rs:148-160, 190-193 - the recorded-only member schema and its projection into the create response.

Model evidence: smithy_query(query="operation", operation="CreateDomain,GetDomain") and smithy_query(query="shape", shape="CreateDomainOutput,GetDomainOutput") on services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json; `OnboardingGeneration` is not a shape in the model ("shape 'OnboardingGeneration' not found"), confirming the member is recorded-only and the recording is the only authority for its value.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `connecthealth-domain-lifecycle`.
2. Step setup#1: POST /domain with a `name` (and no generation-selecting member - none exists). The response is 201; read `$.onboardingGeneration`. Expected `LEGACY`, emulator returns `A2A_STREAMING`.
3. Step task#2: GET /domain/{domainId} for the domain created in step 2. The response is 200; read `$.onboardingGeneration`. Expected `LEGACY`, emulator returns `A2A_STREAMING` (the value read back off the stored record).
4. Both steps must report `LEGACY`, and must report the same value as each other, for the fixture to pass.
