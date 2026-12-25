Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: observabilityadmin.telemetry-rule-invalid-resource-type-enum-rejected
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin.telemetry-rule-invalid-resource-type-enum-rejected|run#8|AssertionError|assert message.startswith(prefix) and message.endswith("]"), (
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 5c9040d027dff6bdf2f4f3f496294c578572bf63

# CreateTelemetryRule enum-constraint ValidationException message omits the rejected value ('Value at ...' instead of "Value '<value>' at ...")

> _Note: this issue was identified against the code base at commit `5c9040d027dff6bdf2f4f3f496294c578572bf63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTelemetryRule

## Description
Cause 1 of 1: the ValidationException the emulator raises for a `Rule.ResourceType` value outside the modeled enum drops the offending value from the standard AWS validation sentence.

AWS: Smithy: CreateTelemetryRule input member `Rule` (TelemetryRule); `TelemetryRule.ResourceType` targets the enum shape `com.amazonaws.observabilityadmin#ResourceType`, whose value set is [AWS::EC2::Instance, AWS::EC2::VPC, AWS::Lambda::Function, AWS::CloudTrail, AWS::EKS::Cluster, AWS::WAFv2::WebACL, AWS::ElasticLoadBalancingV2::LoadBalancer, AWS::Route53Resolver::ResolverEndpoint, AWS::BedrockAgentCore::Runtime, AWS::BedrockAgentCore::Browser, AWS::BedrockAgentCore::CodeInterpreter, AWS::BedrockAgentCore::Gateway, AWS::BedrockAgentCore::Memory, AWS::BedrockAgentCore::WorkloadIdentity, AWS::BedrockAgentCore::PaymentManager, AWS::SecurityHub::Hub, AWS::CloudFront::Distribution, AWS::SecurityHub::HubV2, AWS::CloudWatch::OTelEnrichment, AWS::MSK::Cluster, AWS::S3::Bucket, AWS::Bedrock::KnowledgeBase, AWS::XRay::TransactionSearchConfig, AWS::CloudWatchOmni, AWS::NetworkFirewall::Firewall, AWS::Config::ConfigurationRecorder]; error ValidationException (HTTP 400). AWS refuses a value outside that set with the constraint-violation sentence it uses for every enum member:

  1 validation error detected: Value '<submitted value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<comma-separated enum values>]

Fixed text of that template: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy enum value set: [`, and the closing `]`. Variable parts, all taken from the request and the model: the submitted value (here the request's `Rule.ResourceType`), the lowerCamel member path (`rule.resourceType`), and the enum value set from the model.

Emulator: code and status are right (ValidationException / 400) and the enum value set is listed correctly, but the quoted value and its surrounding `Value '<value>' ` text are missing entirely. The replay recorded:

  1 validation error detected: Value at 'rule.resourceType' failed to satisfy constraint: Member must satisfy enum value set: [AWS::EC2::Instance, ... , AWS::Config::ConfigurationRecorder]

Why: the quoted value is how a client, an SDK retry/validation wrapper, or an operator log tells WHICH submitted value was rejected when a request carries several enum-typed members; a message that names only the member path cannot be parsed for the offending value, and any client or test asserting on AWS's documented validation sentence (as this check does, matching only the stable prefix before the growing enum list) breaks against the emulator even though the request was correctly refused.

Fix: the ValidationException message builder for enum members — `crate::state::telemetry_rule_rejection`, the helper that `CreateTelemetryRule`'s handler calls to produce the refusal reason — must splice the submitted value into the sentence as `Value '<value>' at '<path>' ...`. The same template is used for every enum member this service validates outside the modeled walk (`Rule.TelemetryType`, `Rule.TelemetrySourceTypes` entries), so correct it in the shared builder rather than at one call site.

Traces: observabilityadmin.telemetry-rule-invalid-resource-type-enum-rejected. Handler: services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/create_telemetry_rule.rs lines 178-186 (the ValidationException raised from `telemetry_rule_rejection`).

## Evidence
Check observabilityadmin.telemetry-rule-invalid-resource-type-enum-rejected, CreateTelemetryRule(RuleName=<unique>, Rule={ResourceType: 'AWS::TotallyBogus::NotAResource', TelemetryType: 'Logs'}).

Expected (AWS), ValidationException / HTTP 400, message beginning exactly:
  1 validation error detected: Value 'AWS::TotallyBogus::NotAResource' at 'rule.resourceType' failed to satisfy constraint: Member must satisfy enum value set: [
...and ending with ']' (the bracketed list is the ResourceType enum value set and grows as AWS adds types).

Actual (emulator), ValidationException / HTTP 400, message:
  1 validation error detected: Value at 'rule.resourceType' failed to satisfy constraint: Member must satisfy enum value set: [AWS::EC2::Instance, AWS::EC2::VPC, AWS::Lambda::Function, AWS::CloudTrail, AWS::EKS::Cluster, AWS::WAFv2::WebACL, AWS::ElasticLoadBalancingV2::LoadBalancer, AWS::Route53Resolver::ResolverEndpoint, AWS::BedrockAgentCore::Runtime, AWS::BedrockAgentCore::Browser, AWS::BedrockAgentCore::CodeInterpreter, AWS::BedrockAgentCore::Gateway, AWS::BedrockAgentCore::Memory, AWS::BedrockAgentCore::WorkloadIdentity, AWS::BedrockAgentCore::PaymentManager, AWS::SecurityHub::Hub, AWS::CloudFront::Distribution, AWS::SecurityHub::HubV2, AWS::CloudWatch::OTelEnrichment, AWS::MSK::Cluster, AWS::S3::Bucket, AWS::Bedrock::KnowledgeBase, AWS::XRay::TransactionSearchConfig, AWS::CloudWatchOmni, AWS::NetworkFirewall::Firewall, AWS::Config::ConfigurationRecorder]

Difference: the segment "Value '<submitted ResourceType>' at" is rendered as "Value at" — the quoted submitted value is dropped. Error code, HTTP status and the enum value set all match; only the message text diverges. The assertion that failed:
  AssertionError: expected the enum-constraint refusal "1 validation error detected: Value 'AWS::TotallyBogus::NotAResource' at 'rule.resourceType' failed to satisfy constraint: Member must satisfy enum value set: ["...], got "1 validation error detected: Value at 'rule.resourceType' ..."

## Steps to Reproduce
1. Boot the emulator and point an observabilityadmin client at it.
2. Ensure telemetry evaluation is RUNNING (GetTelemetryEvaluationStatus; StartTelemetryEvaluation if not).
3. Call CreateTelemetryRule(RuleName='<any valid name>', Rule={'ResourceType': 'AWS::TotallyBogus::NotAResource', 'TelemetryType': 'Logs'}).
4. Catch the ClientError and inspect Error.Code and Error.Message.
   - Code is ValidationException (correct).
   - Message starts with "1 validation error detected: Value at 'rule.resourceType' ..." instead of "1 validation error detected: Value 'AWS::TotallyBogus::NotAResource' at 'rule.resourceType' ...".
5. Equivalently: replay check observabilityadmin.telemetry-rule-invalid-resource-type-enum-rejected.
