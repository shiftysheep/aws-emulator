Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudformation.deploy-cfn-acme-domain-validation-endpoint-change-plans-a-replacement acm__cloudformation.deploy-cfn-acme-domain-validation-prevalidation-change-plans-a-conditional-replacement acm__cloudformation.deploy-cfn-acme-endpoint-arn-of-an-existing-endpoint-rejected-as-a-name-conflict acm__cloudformation.deploy-cfn-acme-endpoint-url-getatt-is-the-served-acme-directory-not-the-templated-url
Issue-Key: acm__cloudformation|CreateStack|ValidationError
Issue-Key: acm__cloudformation.deploy-cfn-acme-endpoint-arn-of-an-existing-endpoint-rejected-as-a-name-conflict|run#15|AssertionError|assert status == "ROLLBACK_COMPLETE", (
Issue-Key: acm__cloudformation.deploy-cfn-acme-endpoint-url-getatt-is-the-served-acme-directory-not-the-templated-url|run#9|AssertionError|assert url != _TEMPLATED_URL, "GetAtt EndpointUrl returned the URL the template set"
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudformation#CloudFormation
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# acm__cloudformation: AcmeDomainValidation is an unrecognized resource type, AcmeEndpoint name conflicts are not validated, and GetAtt EndpointUrl echoes the template (3 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three independent root causes in the CloudFormation coverage of ACM's ACME resources. All three must be closed before this issue is submitted.

Cause 1 of 3: the AWS::CertificateManager::AcmeDomainValidation resource type is not registered.
AWS: recorded behavior only. CreateStack with a template declaring AWS::CertificateManager::AcmeDomainValidation is accepted and the stack creates that resource (the recordings then exercise change sets that plan a replacement when the endpoint or the prevalidation setting changes).
Emulator: CreateStack is refused HTTP 400 ValidationError "Template format error: Unrecognized resource types: [AWS::CertificateManager::AcmeDomainValidation]", so both scenarios stop at their first call.
Why: the whole ACME domain-validation deploy path is unreachable from CloudFormation; a template AWS accepts cannot be deployed at all.
Fix: register the AcmeDomainValidation resource type (create/update/delete plus its replacement-triggering properties) in the cloudformation crate's ACM resource provider set.
Traces: acm__cloudformation.deploy-cfn-acme-domain-validation-endpoint-change-plans-a-replacement, acm__cloudformation.deploy-cfn-acme-domain-validation-prevalidation-change-plans-a-conditional-replacement.

Cause 2 of 3: a template naming an already-existing AcmeEndpoint is created instead of being refused as a name conflict.
AWS: recorded behavior only. A stack whose AWS::CertificateManager::AcmeEndpoint names an endpoint that already exists fails early validation and ends ROLLBACK_COMPLETE: the stack events carry one early-validation row (logical id of the resource, type NAME_CONFLICT_VALIDATION, status FAILED, FAIL, /Resources/<LogicalId>) whose reason reads "Resource of type 'AWS::CertificateManager::AcmeEndpoint' with identifier '<existing arn>' already exists." — fixed text around the type name and the identifier from the template. The resource is never started and no endpoint is created.
Emulator: the stack reaches CREATE_COMPLETE ([('Endpoint', 'CREATE_COMPLETE'), ('<stack>', 'CREATE_COMPLETE')]).
Why: a client gets a second stack owning an endpoint that already belongs to another stack, and the pre-create conflict signal AWS emits (which drives stack-level rollback) is absent.
Fix: the AcmeEndpoint resource provider's pre-create existence check and the early-validation (NAME_CONFLICT_VALIDATION) event path in the cloudformation crate.
Traces: acm__cloudformation.deploy-cfn-acme-endpoint-arn-of-an-existing-endpoint-rejected-as-a-name-conflict.

Cause 3 of 3: Fn::GetAtt EndpointUrl of an AcmeEndpoint returns the URL the template set.
AWS: recorded behavior only (documented at acm/acm-acme-endpoints). EndpointUrl is server-assigned: GetAtt "EndpointUrl" returns the ACME directory ACM serves, never the value a template put in Properties.EndpointUrl, and it equals what DescribeAcmeEndpoint and ListAcmeEndpoints report.
Emulator: the stack output equals the templated URL (https://acme.example.com/directory in the recording), i.e. the attribute is read straight back from the template property.
Why: an ACME client handed the stack output talks to whatever host the template named instead of the service's directory, so the deployment is unusable.
Fix: the AcmeEndpoint resource provider's attribute projection — resolve EndpointUrl from the created endpoint's state, not from the request properties.
Traces: acm__cloudformation.deploy-cfn-acme-endpoint-url-getatt-is-the-served-acme-directory-not-the-templated-url.

The server-assigned EndpointUrl's host is separately tracked by open issue 20261118T091700Z-acm-acme-endpoint-endpointurl-is-published-on-the.md; that issue is about the authority ACM publishes, not about GetAtt echoing the template.

## Evidence
Cause 1 — botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::CertificateManager::AcmeDomainValidation].
Cause 2 — "stack naming an existing endpoint ended 'CREATE_COMPLETE': [('Endpoint', 'CREATE_COMPLETE'), ('<stack-name>', 'CREATE_COMPLETE')]"; expected ROLLBACK_COMPLETE with an early-validation row ('Endpoint', 'NAME_CONFLICT_VALIDATION', 'FAILED', 'FAIL', '/Resources/Endpoint') whose reason is "Resource of type 'AWS::CertificateManager::AcmeEndpoint' with identifier '<arn>' already exists."
Cause 3 — 'GetAtt EndpointUrl returned the URL the template set' (the Outputs value equalled the template's Properties.EndpointUrl).

## Steps to Reproduce
1. CreateStack with a template whose Resources declare AWS::CertificateManager::AcmeDomainValidation — the emulator refuses the template outright (cause 1).
2. CreateStack a template with one AWS::CertificateManager::AcmeEndpoint; then CreateStack a second template whose AcmeEndpoint names the first stack's endpoint ARN and wait for a terminal status (cause 2).
3. CreateStack a template whose AcmeEndpoint Properties set EndpointUrl to a fixed URL and whose Outputs export Fn::GetAtt [Endpoint, EndpointUrl]; compare the output with DescribeAcmeEndpoint's EndpointUrl (cause 3).
