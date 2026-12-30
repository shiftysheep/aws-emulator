Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__lambda-web.web-function-revision-under-a-customer-managed-key-serves-without-kms-grants
Issue-Key: kms__lambda-web.web-function-revision-under-a-customer-managed-key-serves-without-kms-grants|run#24|PublishedUrlRejected|url = ctx.endpoint_url(endpoint["domainName"])
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# kms__lambda-web: a CMK-encrypted web-function revision's endpoint is published on an unroutable domainName, so the encrypted revision is never served

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebFunction

## Description
Cause 1 of 1 — the endpoint of a revision encrypted with a customer-managed KMS key is published on a host the emulator does not serve.
AWS: CreateWebFunction with revisionConfig.kmsKeyArn (Smithy: RevisionConfig.kmsKeyArn @length 20..2048, @pattern '^arn:(aws[a-z-]*):kms:[a-z0-9-]+:[0-9]{12}:key/[a-z0-9-]+$') builds the revision and returns endpoint.domainName; an HTTPS request to that name reaches the function's HTTP server, and no KMS grant is needed by the caller (recorded behavior only — the model does not describe endpoint reachability).
Emulator: endpoint.domainName is a synthetic label '<32-hex>.lambda-web.<region>.localhost' (e.g. 'https://94a1c8aaf7cefe6ef9fbaa8e531b422a.lambda-web.us-west-2.localhost') that is not one of the emulator's own hosts and resolves nowhere, so the request is never issued: 'endpoint_url was given https://<hash>.lambda-web.<region>.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'.
Why: a client that encrypts a revision under its own KMS key cannot invoke it at all — the whole 'serves without KMS grants' behaviour is unobservable because the published address is unreachable.
Fix: the endpoint publisher/serializer that fills endpoint.domainName (it must announce a host:port the emulator listens on) and the data-plane listener that serves the web function. Same root cause as the lambda-web issue filed in this sweep for signed/unsigned endpoint GETs; filed separately because it belongs to a different service heading.
Traces: kms__lambda-web.web-function-revision-under-a-customer-managed-key-serves-without-kms-grants.

## Evidence
Expected: an HTTPS GET to endpoint.domainName returns the handler's response for a revision created with revisionConfig.kmsKeyArn set to a customer-managed key, with no KMS grant required of the caller.
Actual: simparity.published.PublishedUrlRejected — "endpoint_url was given https://94a1c8aaf7cefe6ef9fbaa8e531b422a.lambda-web.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:36641/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The host part is generated per run; the defect is that the published name is not an address the emulator serves.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (simparity-behavioral-aws-v1).
2. Create a customer-managed KMS key, then CreateWebFunction with revisionConfig.kmsKeyArn set to that key ARN and endpointConfig {endpointName, endpointType 'HomeRegion', authType 'IamAuth'}.
3. Wait for the revision to reach Active and read endpoint.domainName from GetWebFunctionEndpoint.
4. Send a SigV4-signed HTTPS GET to that domainName — the name does not resolve to the emulator, so the handler's response is never served.
