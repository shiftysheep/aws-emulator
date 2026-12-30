Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: servicecatalog__ssm.service-action-naming-missing-document-rejected
Issue-Key: servicecatalog__ssm.service-action-naming-missing-document-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# servicecatalog: CreateServiceAction accepts an SSM_AUTOMATION definition naming a document that does not exist

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateServiceAction

## Description
Cause 1 of 1: the SSM_AUTOMATION service-action definition is stored without resolving the runbook it names.

AWS: CreateServiceAction with DefinitionType `SSM_AUTOMATION` and a Definition whose `Name` is an SSM document that does not exist is refused with HTTP 400 `InvalidParametersException` and the message `Document with name <documentName> does not exist.`, and ListServiceActions never lists the action. Smithy (com-amazonaws-servicecatalog): CreateServiceAction models InvalidParametersException (client, HTTP 400). Message fixed text: `Document with name ` and ` does not exist.`; the variable part is the document name taken from the request's Definition['Name'].
Emulator: returns HTTP 200 with a full ServiceActionDetail — `{'ServiceActionSummary': {'Id': 'act-<...>', 'Name': <action>, 'DefinitionType': 'SSM_AUTOMATION'}, 'Definition': {'Parameters': '[]', 'Name': <nonexistent document>, 'Version': '1'}}` — and the action is created.
Why: Service Catalog validates the cross-service reference at definition time precisely so a provisioned-product self-service action cannot be published against a runbook that is not there. A client gets a stored action AWS would have refused, and the failure moves to end users invoking the action. The check's control leg shows the identical request IS accepted once the document exists, so the only divergence is the missing existence check.
Fix: the Definition['Name'] resolution in the Service Catalog CreateServiceAction handler for DefinitionType SSM_AUTOMATION — resolve the SSM document before persisting the action.
Traces: servicecatalog__ssm.service-action-naming-missing-document-rejected.

## Evidence
Expected: ('InvalidParametersException', 'Document with name <documentName> does not exist.') and ListServiceActions showing only the pre-existing control action.
Actual: `expected a refusal, the call returned {'ServiceActionDetail': {'ServiceActionSummary': {'Id': 'act-gaypp62njlsi4', 'Name': '<action>', 'DefinitionType': 'SSM_AUTOMATION'}, 'Definition': {'Parameters': '[]', 'Name': '<nonexistent document>', 'Version': '1'}}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`.

## Steps to Reproduce
1. servicecatalog:CreateServiceAction with Name=<action>, DefinitionType='SSM_AUTOMATION', Definition={'Name': '<a document name that was never created>', 'Version': '1', 'AssumeRole': ..., 'Parameters': '[]'}.
2. Expect HTTP 400 InvalidParametersException 'Document with name <documentName> does not exist.'; the emulator returns 200 with a ServiceActionDetail.
3. ListServiceActions — AWS lists only the control action, the emulator lists the refused one.
4. ssm:CreateDocument that document and repeat the identical request: it must now be accepted (the emulator already accepts it, so only step 2 diverges).
