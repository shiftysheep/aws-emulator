Issue-Source: trace-sweep-divergence
Issue-Trace: rtbfabric-built-in-module-discovery-reads
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rtbfabric-built-in-module-discovery-reads
Issue-Shape-Id: com.amazonaws.rtbfabric#RTBFabric
Issue-Key: rtbfabric|GetAvailableModule|2xx->2xx|$.description
Issue-Key: rtbfabric|GetAvailableModuleVersion|2xx->2xx|$.configurableActions[*]
Issue-Key: rtbfabric|GetAvailableModuleVersion|2xx->2xx|$.configurationSchema
Issue-Finder-Service: com.amazonaws.rtbfabric#RTBFabric
Issue-Trace-Services: com.amazonaws.rtbfabric#RTBFabric
Issue-Commit: 41f4b68c555944b5f17811ddb091688115c9a4f1

# Built-in module catalog metadata diverges from AWS on the no-bid module's description and version record

> _Note: this issue was identified against the code base at commit `41f4b68c555944b5f17811ddb091688115c9a4f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAvailableModule

## Description
Two net-new root causes in the rtbfabric built-in module catalog's read surface. The catalog now holds the documented built-in ids (module-rateLimiter, module-openrtbAttributeFilter, module-noBid) and its not-found refusals name the module and version, so the two causes of the open issue 20261216T221259Z-rtbfabric-rtb-fabric-module-catalog-holds-invented-built-ins.md are not these; what still diverges is the PAYLOAD the catalog reads return for the AWS no-bid built-in. Neither cause is covered by the other open rtbfabric issues (20261207T212905Z-rtbfabric-updatelinkroutingrule-wrong-behavior.md, which concerns UpdateLinkRoutingRule's terminal-link check, or 20261209T124555Z-cloudformation-rtbfabric-cloudformation-registers-no-aws-rtbfabric-resource-type-so.md, which concerns CloudFormation resource-type registration). Both causes are static catalog data this emulator authored, not a per-run value.

Cause 1 of 2: GetAvailableModule returns a description for the AWS no-bid built-in that is not the one AWS publishes for it.
Fixture/step: rtbfabric-built-in-module-discovery-reads#task#2.
AWS: GetAvailableModule (Smithy: GET /available-modules/{moduleId}, HTTP 200, output member `description` -> ModuleDescription, @length max 1024) returns the module's published description verbatim; the model does not enumerate catalog contents, so the text itself is recorded behavior only. The recording shows the no-bid built-in described as "Returns a no-bid response for a share of the link's bid requests without forwarding them." — that whole sentence is fixed text belonging to the module, with no variable part taken from the request or from state.
Emulator: answers HTTP 200 (matching) but with `description` = "Answers a bid request with a no-bid, carrying it no further.", an emulator-authored paraphrase. The replay reports: `$.description: value_mismatch (expected "Returns a no-bid response for a share of the link's bid requests without forwarding them.", got 'Answers a bid request with a no-bid, carrying it no further.')`. Note the substantive difference, not just wording: AWS's text says the module no-bids a SHARE of the link's bid requests (i.e. it is a sampled/proportional no-bid), which is also what the configuration parameters in cause 2 imply; the emulator's text says it no-bids every request.
Why: a client or console that surfaces the catalog description to an operator choosing a built-in is shown a different capability from the one AWS documents — in particular it loses the fact that the module applies to a share of traffic — so module selection is made on wrong information. Assertions on the catalog text in customer tests also fail.
Fix: the catalog data behind the module reads — the AVAILABLE_MODULES entry for the no-bid built-in in the service's module-catalog state, whose `description` field must carry AWS's published sentence; GetAvailableModule's handler reads it unchanged and needs no edit.
Traces: rtbfabric-built-in-module-discovery-reads#task#2 (GetAvailableModule, expected 200 / actual 200, body member $.description).

Cause 2 of 2: GetAvailableModuleVersion returns the no-bid built-in's published version with a configurable action AWS does not report for it and with no configurationSchema at all.
Fixture/step: rtbfabric-built-in-module-discovery-reads#task#4.
AWS: GetAvailableModuleVersion (Smithy: GET /available-modules/{moduleId}/versions/{version}, HTTP 200; output `configurableActions` -> ConfigurableActionList, required, @uniqueItems, @length 1..16 over the ConfigurableAction enum FILTER|ENRICH_REQUEST_EXT|ENRICH_REQUEST_HEADERS|OBSERVE; output `configurationSchema` -> ConfigurationSchema, a JSON Schema document as a string, @length max 32768, documented as "a JSON Schema ... for the parameters that you pass in configurationValues"). The catalog's per-version contents are recorded behavior only. The recording for the no-bid built-in's published version carries NO entry at configurableActions[0] and DOES carry a configurationSchema: a JSON Schema object ("$schema": "https://json-schema.org/draft/2020-12/schema", type object, additionalProperties false) whose properties are the module's two parameters — `reason`, a string with minLength 1, maxLength 50 and a pattern, and `reasonCode`, an integer bounded 0..10. The schema's structure and the names/bounds of those two parameters are the requirement; it is the module's own published document, not a per-run value.
Emulator: answers HTTP 200 with configurableActions = ["FILTER"] and omits configurationSchema entirely. The replay reports: `$.configurableActions[0]: extra (expected None, got 'FILTER')` and `$.configurationSchema: missing (expected '{ "$schema": "https://json-schema.org/draft/2020-12/schema", "type": "object", "additionalProperties": false, "properties": { "reason": {...}, "reasonCode": {...} } }', got None)`. In the catalog state the no-bid version record sets configurable_actions to the FILTER capability and configuration_schema to None, while the other two built-ins do carry schemas — so the omission is specific to this entry.
Why: configurationSchema is the ONLY thing that tells a client what to put in configurationValues when it attaches the module to a flow, so with it absent a client cannot build a valid attachment for the AWS no-bid built-in at all, and anything that validates configurationValues against the module's schema before calling has nothing to validate against. The spurious FILTER capability additionally misreports what the version can be configured to do and what permission it needs, so capability/permission pre-checks on the client side diverge from AWS.
Fix: the same catalog data — the AvailableModuleVersion record for the no-bid built-in's published version in the service's module-catalog state: its configurable_actions list must match what AWS reports for that version (the recorded response carries no first element) and its configuration_schema must carry the module's published JSON Schema for `reason`/`reasonCode` rather than None. The GetAvailableModuleVersion handler and serializer already project both members correctly for the other built-ins.
Traces: rtbfabric-built-in-module-discovery-reads#task#4 (GetAvailableModuleVersion, expected 200 / actual 200, body members $.configurableActions and $.configurationSchema).

## Evidence
Fixture rtbfabric-built-in-module-discovery-reads, replayed against the emulator (trace set simparity-wire-aws-v1; 54 steps, 52 passed, 2 mismatched). Both steps answer the expected HTTP 200; the divergence is wholly in the response body.

Cause 1 — step task#2, operation GetAvailableModule (divergence_key service=rtbfabric|GetAvailableModule|status=200->200|keys=$.description):
  expected $.description: "Returns a no-bid response for a share of the link's bid requests without forwarding them."
  actual   $.description: "Answers a bid request with a no-bid, carrying it no further."
  verdict: mismatch (value_mismatch), expected_status 200, actual_status 200.
Source of the actual value: the no-bid entry of the static AVAILABLE_MODULES table in services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/modules.rs (description field of the module-noBid entry, around line 321).

Cause 2 — step task#4, operation GetAvailableModuleVersion (divergence_key service=rtbfabric|GetAvailableModuleVersion|status=200->200|keys=$.configurableActions[0],$.configurationSchema):
  $.configurableActions[0]: extra — expected no element at index 0, actual 'FILTER'.
  $.configurationSchema: missing — expected the JSON Schema document
    {
      "$schema": "https://json-schema.org/draft/2020-12/schema",
      "type": "object",
      "additionalProperties": false,
      "properties": {
        "reason": { "type": "string", "minLength": 1, "maxLength": 50, "pattern": "^[a-zA-Z0-9]*\\z" },
        "reasonCode": { "type": "integer", "minimum": 0, "maximum": 10 }
      }
    }
  actual: member absent from the response.
  verdict: mismatch, expected_status 200, actual_status 200.
Source of the actual values: the AvailableModuleVersion record for version 1.0.0 inside the module-noBid entry of AVAILABLE_MODULES in services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/modules.rs (permissions/configurable_actions/configuration_schema fields, around lines 327-336), where configuration_schema is None while the rate-limiter and OpenRTB-attribute built-ins each carry a schema constant (OPENRTB_ATTRIBUTE_SCHEMA, RATE_LIMITER_SCHEMA, around lines 241-253).

Model references used: smithy_query(query="operation", operation="GetAvailableModule,GetAvailableModuleVersion") — GetAvailableModule GET /available-modules/{moduleId} 200, output description -> ModuleDescription (@length max 1024); GetAvailableModuleVersion GET /available-modules/{moduleId}/versions/{version} 200, output configurableActions required @length 1..16 @uniqueItems, configurationSchema @length max 32768. smithy_query(query="shape", shape="ConfigurableAction,ConfigurationSchema,ModuleDescription") — ConfigurableAction values FILTER, ENRICH_REQUEST_EXT, ENRICH_REQUEST_HEADERS, OBSERVE; ConfigurationSchema documented as the JSON Schema for the parameters passed in configurationValues.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it; point an rtbfabric client (or the replay harness) at its data listener.
2. Cause 1: call GetAvailableModule(moduleId="module-noBid") — GET /available-modules/module-noBid. Observe HTTP 200 whose `description` is "Answers a bid request with a no-bid, carrying it no further." instead of AWS's "Returns a no-bid response for a share of the link's bid requests without forwarding them.".
3. Cause 2: call GetAvailableModuleVersion(moduleId="module-noBid", version="1.0.0") — GET /available-modules/module-noBid/versions/1.0.0. Observe HTTP 200 whose `configurableActions` contains "FILTER" (an entry AWS's recorded response does not carry) and which has no `configurationSchema` member at all, instead of the published JSON Schema describing the module's `reason` (string, minLength 1, maxLength 50, patterned) and `reasonCode` (integer 0..10) parameters. Compare with GetAvailableModuleVersion(moduleId="module-rateLimiter", version="1.0.0"), which does return a configurationSchema, to see that the omission is specific to this catalog entry.
4. Re-replay the wire corpus and confirm fixture rtbfabric-built-in-module-discovery-reads passes at BOTH steps task#2 and task#4 — closing only one of the two leaves the other mismatched.
