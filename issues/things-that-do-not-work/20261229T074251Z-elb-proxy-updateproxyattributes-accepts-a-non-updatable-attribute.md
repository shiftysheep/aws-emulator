Issue-Source: trace-sweep-divergence
Issue-Trace: elb-proxy-internal-proxy-attribute-configuration-network-updates
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elb-proxy-internal-proxy-attribute-configuration-network-updates
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy|UpdateProxyAttributes|4xx->2xx|$.__type
Issue-Key: elb-proxy|UpdateProxyAttributes|4xx->2xx|$.message
Issue-Key: elb-proxy|UpdateProxyAttributes|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 3000af6679f4e20e096ac285f3fd4a2511fd302c

# elb-proxy UpdateProxyAttributes accepts a non-updatable attribute instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `3000af6679f4e20e096ac285f3fd4a2511fd302c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProxyAttributes

## Description
UpdateProxyAttributes has no updatability check on the attribute keys it is handed: an attribute that the service treats as fixed for the life of the proxy (here the WAF association key `waf.web_acl_arn`) is accepted and applied instead of being refused.

Cause 1 of 1: UpdateProxyAttributes accepts a non-updatable proxy attribute key.

AWS: recorded behavior only — the Smithy model (services/service-com-amazonaws-elbproxy-elbproxy) constrains only shape and size: UpdateProxyAttributesRequest.attributes is a required ProxyAttributeList of Attribute{key: ProxyAttributeKey @length(1,1024), value: ProxyAttributeValue @length(max 2048)}, and it models ValidationException (httpError 400, 'The input does not satisfy the constraints specified by an AWS service.'). It does not enumerate the attribute keys nor say which are updatable, so the rule comes from the recording: a request whose attributes list names an attribute the service does not allow to be changed on an existing proxy is rejected, with no attribute applied. The recorded response is HTTP 400 with `__type` = `com.amazon.coral.validate#ValidationException` and message `Attribute waf.web_acl_arn can't be updated`. Message template: the fixed text is `Attribute ` ... ` can't be updated`; the only variable part is the offending attribute key, taken verbatim from the request's attributes[].key (`waf.web_acl_arn` in this recording — a recorded value, not part of the requirement). Status and error code are requirements: 400 and the `com.amazon.coral.validate#ValidationException` type shown by the recording.

Emulator: answers HTTP 200 with an UpdateProxyAttributesResponse body. Replay reports `status: expected 400, got 200`, `$.__type: missing (expected 'com.amazon.coral.validate#ValidationException', got None)` and `$.message: missing (expected "Attribute waf.web_acl_arn can't be updated", got None)`. So no error envelope is produced at all and the update is treated as successful.

Why: a client that relies on AWS's behavior cannot tell that its request was invalid. The SDK raises no ValidationException, so configuration code that probes which attributes are mutable (or that reconfigures a WAF association through UpdateProxyAttributes rather than the dedicated association API) concludes the change took effect. Worse, the emulator's proxy state now carries a mutated value for an attribute real AWS keeps fixed, so every later GetProxyAttributes/DescribeProxy read in the same session diverges from AWS even for steps that are not themselves exercising this error path, and negative tests asserting the 400 pass vacuously.

Fix: the UpdateProxyAttributes handler's request validation in the elb-proxy service crate — before any attribute is written to proxy state, each requested attributes[].key must be checked against the set of attributes the service allows to be updated on an existing proxy, and a key outside that set must short-circuit to a 400 ValidationException rendered with `__type` `com.amazon.coral.validate#ValidationException` and the `Attribute <key> can't be updated` message, leaving proxy state untouched. The same classification table should back GetProxyAttributes' reporting of those attributes.

Traces: elb-proxy-internal-proxy-attribute-configuration-network-updates#task#13 (divergence_key service=elb-proxy|UpdateProxyAttributes|status=400->200|keys=$.__type,$.message,status). Not covered by any open elb-proxy issue: the open issues concern CreateProxy's internet-facing/internal addressability pair, the GetProxyUpdate stub, and dnsName generation for internal proxies — none of them validate UpdateProxyAttributes input.

## Evidence
Fixture elb-proxy-internal-proxy-attribute-configuration-network-updates, step task#13, operation UpdateProxyAttributes (verdict: mismatch).

Expected (recorded AWS response):
  HTTP 400
  $.__type   = "com.amazon.coral.validate#ValidationException"
  $.message  = "Attribute waf.web_acl_arn can't be updated"

Actual (emulator):
  HTTP 200
  $.__type   = absent
  $.message  = absent
  body is a successful UpdateProxyAttributesResponse

Replay detail, verbatim:
  status: expected 400, got 200
  $.__type: missing (expected 'com.amazon.coral.validate#ValidationException', got None)
  $.message: missing (expected "Attribute waf.web_acl_arn can't be updated", got None)

Model support (smithy_query on services/service-com-amazonaws-elbproxy-elbproxy/smithy-model/com-amazonaws-elbproxy-elbproxy.json): UpdateProxyAttributes errors = [ResourceNotFoundException 404, ValidationException 400, InternalServerException 500, ThrottlingException 429]; Attribute.key -> ProxyAttributeKey @length(min 1, max 1024); the model enumerates no attribute keys and no updatability rule, so the key-level rule is recorded behavior only.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `elb-proxy-internal-proxy-attribute-configuration-network-updates` up to step `task#13`: it creates an internal elb-proxy, configures its attributes, then calls UpdateProxyAttributes on the existing proxy ARN with an attributes list naming the non-updatable WAF association key (`waf.web_acl_arn`).
3. Observe the emulator answers HTTP 200 with an UpdateProxyAttributesResponse instead of HTTP 400 with __type `com.amazon.coral.validate#ValidationException` and message `Attribute waf.web_acl_arn can't be updated`.
4. Follow with GetProxyAttributes on the same proxy to see the attribute was actually mutated, which AWS would never allow.
