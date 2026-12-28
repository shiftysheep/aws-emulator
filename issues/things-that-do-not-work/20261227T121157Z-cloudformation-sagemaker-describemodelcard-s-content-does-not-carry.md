Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sagemaker.deploy-sagemaker-cfn-modelcard-invalid-status-rejected
Issue-Key: cloudformation__sagemaker.deploy-sagemaker-cfn-modelcard-invalid-status-rejected|run#22|KeyError|json.loads(control["Content"])["model_overview"]["model_description"])
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sagemaker#SageMaker
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__sagemaker: DescribeModelCard's Content does not carry the submitted model_overview, so the model-card round trip cannot be read back

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeModelCard

## Description
1 net-new root cause in this service.

Cause 1 of 1: the Content a model card is created with is not returned by DescribeModelCard.
AWS: AWS::SageMaker::ModelCard stores the Content document verbatim; DescribeModelCard returns it in the Content member, so `json.loads(Content)["model_overview"]["model_description"]` resolves to the value the template submitted. Smithy: sagemaker DescribeModelCard output member Content carries the model card's JSON schema document, whose `model_overview` object is the standard top-level section.
Emulator: the Content that comes back has no `model_overview` key at all — reading it raises KeyError — so the control arm of the invalid-status check cannot verify the card it created and the check errors out before the negative assertion.
Why: a client that stores model documentation in a model card and reads it back gets a document missing the section it wrote; nothing round-trips.
Fix: the AWS::SageMaker::ModelCard resource handler / SageMaker's model-card state, so the submitted Content document is stored and returned unchanged by DescribeModelCard.
Traces: cloudformation__sagemaker.deploy-sagemaker-cfn-modelcard-invalid-status-rejected

## Evidence
deploy-sagemaker-cfn-modelcard-invalid-status-rejected:
  expected: json.loads(DescribeModelCard.Content)['model_overview']['model_description'] equals the description the template submitted
  actual:   KeyError: 'model_overview'  (the returned Content has no model_overview section)

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack with an AWS::SageMaker::ModelCard whose Content is a JSON document containing {"model_overview": {"model_description": "..."}} and Status Draft.
3. DescribeModelCard(ModelCardName=<name>) and json.loads its Content: the model_overview key is absent.
