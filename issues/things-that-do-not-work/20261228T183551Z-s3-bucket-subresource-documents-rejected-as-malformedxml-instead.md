Issue-Source: trace-sweep-divergence
Issue-Trace: s3-cors-rule-methods-wildcards-ids-and-counts
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-cors-rule-methods-wildcards-ids-and-counts s3-notification-documents-4
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketCors|2xx->4xx|$
Issue-Key: s3|PutBucketCors|2xx->4xx|status
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketNotificationConfiguration|4xx->4xx|$.Error.Message
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1fa44aa654b9ac5784e8670be9865fc2ef15cbfb

# s3 bucket subresource documents rejected as MalformedXML instead of validated per member

> _Note: this issue was identified against the code base at commit `1fa44aa654b9ac5784e8670be9865fc2ef15cbfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketCors

## Description
This bundle carries 2 causes sharing one fault: the emulator's bucket-subresource document handling falls back to a blanket MalformedXML schema refusal instead of applying the per-member rules S3 applies. In one case that rejects a document S3 accepts; in the other it hides which member of an accepted-shape document broke a length limit.

Cause 1 of 2: PutBucketCors refuses a valid CORS configuration with MalformedXML.
AWS: Smithy: PutBucketCors, PUT /{Bucket}?cors, required httpPayload CORSConfiguration; success is 200 with an empty body (output_shape Unit). A CORS configuration whose rules use the method/wildcard/ID/rule-count combinations exercised here is within the published schema and is accepted.
Emulator: answers 400 with Error.Code 'MalformedXML' and Error.Message 'The XML you provided was not well-formed or did not validate against our published schema' instead of 200 with an empty body.
Why: the bucket's CORS configuration is never stored, so every later browser-origin read of that bucket behaves as if no CORS rules exist, and the caller is told its document violates a schema it actually satisfies — with no indication of which rule or element is at fault, since MalformedXML names nothing.
Fix: the PutBucketCors handler's CORSConfiguration validation — the rule parser must accept the wildcard/method/ID/rule-count forms the schema permits rather than failing the whole document.
Traces: s3-cors-rule-methods-wildcards-ids-and-counts#task#11.

Cause 2 of 2: PutBucketNotificationConfiguration with an over-long configuration Id answers MalformedXML instead of the modeled argument error.
AWS: Smithy: PutBucketNotificationConfiguration, PUT /{Bucket}?notification, required httpPayload NotificationConfiguration; its per-destination configurations carry an Id -> NotificationId ('An optional unique identifier for configurations in a notification configuration'). Recorded behavior: an Id longer than the permitted 255 characters is refused 400 with Error.Code 'InvalidArgument' and Error.Message 'ID length exceeded allowed limit of 255', plus Error.ArgumentName 'Id' and Error.ArgumentValue echoing the submitted identifier. The fixed text is 'ID length exceeded allowed limit of ' followed by the limit (255); ArgumentName is the fixed member name 'Id' and ArgumentValue is the value taken verbatim from the request document.
Emulator: answers 400 with Error.Code 'MalformedXML' and Error.Message 'The XML you provided was not well-formed or did not validate against our published schema', and omits both Error.ArgumentName and Error.ArgumentValue.
Why: the document is well-formed and schema-valid; only one member exceeds a length limit. A caller told MalformedXML re-validates its XML against the schema, finds nothing, and never learns that Id is the member to shorten — the two elements that would have said so (ArgumentName, ArgumentValue) are not emitted at all.
Fix: the PutBucketNotificationConfiguration handler's validation — enforce the NotificationId length limit as an InvalidArgument refusal carrying ArgumentName/ArgumentValue, instead of routing length violations into the generic MalformedXML path.
Traces: s3-notification-documents-4#task#13.

## Evidence
Cause 1 — PutBucketCors, fixture s3-cors-rule-methods-wildcards-ids-and-counts step task#11: status expected 200, got 400; body expected the empty success document ({}), got Error{Code: 'MalformedXML', Message: 'The XML you provided was not well-formed or did not validate against our published schema'}.

Cause 2 — PutBucketNotificationConfiguration, fixture s3-notification-documents-4 step task#13: status 400 both sides; $.Error.Code expected 'InvalidArgument', got 'MalformedXML'; $.Error.Message expected 'ID length exceeded allowed limit of 255', got 'The XML you provided was not well-formed or did not validate against our published schema'; $.Error.ArgumentName missing (expected 'Id'); $.Error.ArgumentValue missing (expected the over-length Id value submitted in the request document).

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout.
2. Cause 1: fixture s3-cors-rule-methods-wildcards-ids-and-counts, step task#11 — PutBucketCors with a CORSConfiguration exercising wildcard origins/methods, rule IDs and multiple rules; observe 400 MalformedXML instead of 200 with an empty body.
3. Cause 2: fixture s3-notification-documents-4, step task#13 — PutBucketNotificationConfiguration with a configuration Id longer than 255 characters; inspect Error.Code, Error.Message and the presence of Error.ArgumentName/Error.ArgumentValue.
