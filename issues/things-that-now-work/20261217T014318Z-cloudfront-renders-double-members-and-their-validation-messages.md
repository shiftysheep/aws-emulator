Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-response-headers-policy-server-timing-sampling-range
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-response-headers-policy-server-timing-sampling-range
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateResponseHeadersPolicy|2xx->2xx|$.ResponseHeadersPolicy.ResponseHeadersPolicyConfig.ServerTimingHeadersConfig.SamplingRate
Issue-Key: cloudfront|UpdateResponseHeadersPolicy|2xx->2xx|$.ResponseHeadersPolicy.ResponseHeadersPolicyConfig.ServerTimingHeadersConfig.SamplingRate
Issue-Key: cloudfront|GetResponseHeadersPolicyConfig|2xx->2xx|$.ResponseHeadersPolicyConfig.ServerTimingHeadersConfig.SamplingRate
Issue-Key: cloudfront|UpdateResponseHeadersPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# CloudFront renders double members and their validation messages in non-AWS numeric form

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResponseHeadersPolicy

## Description
ResponseHeadersPolicyServerTimingHeadersConfig.SamplingRate is a Smithy `double` (@range min 0.0 max 100.0). AWS's REST-XML serializer renders a double with a decimal point, and its validation messages render a double in Java scientific notation; the emulator renders integral doubles as bare integers and small doubles in plain decimal, on every operation that carries this member.

Cause 1 of 4: CreateResponseHeadersPolicy serializes SamplingRate without its fractional part.
AWS: Smithy ResponseHeadersPolicyServerTimingHeadersConfig.SamplingRate targets SamplingRate (type double, @range 0.0-100.0). The recorded 201 response renders a submitted sampling rate of 50 as '50.0'.
Emulator: renders '50' in the same element.
Why: a client that parses the element as a double is fine, but one that compares the serialized document (SDK response-shape assertions, XML-diff tooling, signature/ETag-stable fixtures) sees a different document than AWS returns for the same configuration.
Fix: the REST-XML serializer for double members in the cloudfront service crate must always emit a decimal point.
Traces: cloudfront-response-headers-policy-server-timing-sampling-range#setup#1 (this cluster also reports $headers.location, which belongs to the open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md and is not this issue's subject).

Cause 2 of 4: UpdateResponseHeadersPolicy serializes SamplingRate without its fractional part.
AWS: the recorded 200 response renders a sampling rate of 100 as '100.0'.
Emulator: '100'.
Why: as cause 1, on the update path.
Fix: same serializer.
Traces: cloudfront-response-headers-policy-server-timing-sampling-range#task#2 (and #task#5 in the same cluster).

Cause 3 of 4: GetResponseHeadersPolicyConfig serializes SamplingRate without its fractional part.
AWS: the recorded 200 renders '100.0'.
Emulator: '100'.
Why: as cause 1, on the read-back path — so a config read back from the emulator does not equal the config AWS returns.
Fix: same serializer.
Traces: cloudfront-response-headers-policy-server-timing-sampling-range#task#4 (and #task#7 in the same cluster).

Cause 4 of 4: the range-validation message prints the offending double in plain decimal where AWS prints scientific notation.
AWS: rejecting a negative sampling rate is 400 with "1 validation error detected: Value '<value>' at 'responseHeadersPolicyConfig.serverTimingHeadersConfig.samplingRate' failed to satisfy constraint: Member must have value greater than or equal to 0.0" — fixed text plus the member path and the submitted value, the value rendered the way AWS renders a double in a validation message (the recording shows -0.0001 as '-1.0E-4').
Emulator: same message with the value rendered '-0.0001'.
Why: the message is a requirement; a negative-path test asserting CloudFront's text does not match.
Fix: the double-to-string formatting used by the constraint-violation message builder.
Traces: cloudfront-response-headers-policy-server-timing-sampling-range#task#6.

## Evidence
Cluster service=cloudfront|CreateResponseHeadersPolicy|status=201->201: "$.ResponseHeadersPolicy.ResponseHeadersPolicyConfig.ServerTimingHeadersConfig.SamplingRate: value_mismatch (expected '50.0', got '50')". Cluster service=cloudfront|UpdateResponseHeadersPolicy|status=200->200 (2 steps): "expected '100.0', got '100'". Cluster service=cloudfront|GetResponseHeadersPolicyConfig|status=200->200 (2 steps): "$.ResponseHeadersPolicyConfig.ServerTimingHeadersConfig.SamplingRate: expected '100.0', got '100'". Cluster service=cloudfront|UpdateResponseHeadersPolicy|status=400->400: message expected "...Value '-1.0E-4' at 'responseHeadersPolicyConfig.serverTimingHeadersConfig.samplingRate' failed to satisfy constraint: Member must have value greater than or equal to 0.0", got the same text with "Value '-0.0001'".

## Steps to Reproduce
1. Replay cloudfront-response-headers-policy-server-timing-sampling-range#setup#1: POST /2020-05-31/response-headers-policy with ServerTimingHeadersConfig SamplingRate 50 — expect the response element '50.0', observe '50'. 2. Replay #task#2 (UpdateResponseHeadersPolicy, rate 100) and #task#4 (GetResponseHeadersPolicyConfig) — expect '100.0', observe '100'. 3. Replay #task#6: update with samplingRate -0.0001 — expect the validation message to print the value as '-1.0E-4'.
