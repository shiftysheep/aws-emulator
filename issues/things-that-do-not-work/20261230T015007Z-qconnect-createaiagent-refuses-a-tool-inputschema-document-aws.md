Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: qconnect.create-ai-agent-tool-override-json-path-over-4096-characters-rejected
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: qconnect|CreateAIAgent|ValidationException
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: f4940c32886d758e921d6233495eb405705331a1

# qconnect CreateAIAgent refuses a tool inputSchema document AWS accepts: 'input nests deeper than the limit of 127'

> _Note: this issue was identified against the code base at commit `f4940c32886d758e921d6233495eb405705331a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAIAgent

## Description
REOPENS 20261029T203651Z-qconnect-createaiagent-stub.md: its fix left the call refused.

AWS: Smithy (services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json) — CreateAIAgent.configuration targets the AIAgentConfiguration union; its orchestrationAIAgentConfiguration member targets OrchestrationAIAgentConfiguration, whose .toolConfigurations is a ToolConfigurationList of ToolConfiguration; ToolConfiguration.inputSchema targets JSONDocument, a @document (@sensitive) member, i.e. a free-form JSON document with NO modeled depth, size or shape constraint, and ToolConfiguration.overrideInputValues is a ToolOverrideInputValueList whose entries carry a jsonPath. The recording shows the real service ACCEPTING CreateAIAgent(type='ORCHESTRATION', configuration.orchestrationAIAgentConfiguration.toolConfigurations=[{toolName, toolType='RETURN_TO_CONTROL', inputSchema=<a nested JSON-Schema object declaring two 64-segment property chains, i.e. roughly 130 levels of nested objects/properties>, overrideInputValues=[{jsonPath=<a 4096-character '$.a.b.c…' path>, value={constant:{type:'STRING',value:'open'}}}]}]) with HTTP 200 and storing the 4096-character jsonPath byte-for-byte (ListAIAgents reads it back unchanged); only the sibling request whose jsonPath is 4097 characters is refused, and that refusal is BadRequestException / 'Invalid request body' (fixed text, no variable part).
Emulator: that accepted request is refused with HTTP 400, code 'ValidationException' and message 'input nests deeper than the limit of 127' — a message AWS does not send for this operation, naming a nesting limit the model does not state. The refusal happens before the agent is created, so the check never reaches the jsonPath boundary it exists to probe: no AI agent is created at all and the over-limit path is unobservable.
Why: a client cannot create an ORCHESTRATION AI agent whose tool declares a realistic nested JSON-Schema inputSchema — exactly the normal use of a @document member — even though AWS accepts it. The whole orchestration tool surface is unreachable for such schemas, and the error class/message a caller sees ('ValidationException' with an internal depth-limit text) matches nothing AWS emits, so no client error handler is written for it.
Fix: the nesting-depth guard in the request-body deserialization path that CreateAIAgent runs through (services/service-com-amazonaws-qconnect-wisdomservice/src/ops/create_ai_agent.rs and the crate's shared restJson1 body-deserialization/validation layer) — a @document member such as ToolConfiguration.inputSchema must be accepted at the depth AWS accepts (a ~130-level JSON-Schema object here) rather than rejected by a 127-level counter, and whatever body-level refusal remains must not be reported as the operation's modeled ValidationException with this invented message. Once the request is accepted, the check's remaining requirements must hold: the 4096-character jsonPath is stored exactly and read back through ListAIAgents, while a 4097-character jsonPath is refused BadRequestException / 'Invalid request body' and leaves no agent of that name on the assistant.
Traces: qconnect.create-ai-agent-tool-override-json-path-over-4096-characters-rejected — the Connect instance, assistant, integration association and AI prompt it builds first were all created successfully; the failure is the first CreateAIAgent call.

## Evidence
Suite simparity-behavioral-aws-v1: Total 59/74 passed; qconnect 59/69 (10 failed).

qconnect.create-ai-agent-tool-override-json-path-over-4096-characters-rejected
  setup (all succeeded): Connect CreateInstance -> ACTIVE; CreateAssistant(type='AGENT') -> ACTIVE; CreateIntegrationAssociation(IntegrationType='WISDOM_ASSISTANT'); CreateAIPrompt(type='ORCHESTRATION', templateType='TEXT', apiFormat='MESSAGES').
  call: CreateAIAgent(assistantId=A, name=<unique>, type='ORCHESTRATION', visibilityStatus='SAVED', configuration={'orchestrationAIAgentConfiguration': {'orchestrationAIPromptId': P, 'connectInstanceArn': <instance ARN>, 'toolConfigurations': [{'toolName': 'lookup_ticket', 'toolType': 'RETURN_TO_CONTROL', 'inputSchema': <object nesting two 64-segment property chains>, 'overrideInputValues': [{'jsonPath': <4096 characters>, 'value': {'constant': {'type': 'STRING', 'value': 'open'}}}]}]}})
  expected: HTTP 200; aiAgent.aiAgentId is a UUID; ListAIAgents reads the stored overrideInputValues[0].jsonPath back as the same 4096 characters.
  actual:   botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateAIAgent operation: input nests deeper than the limit of 127

Not reached because of the above (still part of the fix's acceptance):
  expected: the sibling CreateAIAgent whose jsonPath is 4097 characters -> ('BadRequestException', 'Invalid request body'), and the refused agent's name absent from ListAIAgents while the accepted one is listed.

## Steps to Reproduce
1. Connect CreateInstance(IdentityManagementType='CONNECT_MANAGED', InstanceAlias=<unique lowercase>) and poll DescribeInstance to ACTIVE; keep its ARN.
2. qconnect CreateAssistant(name=<unique>, type='AGENT'); poll GetAssistant to ACTIVE; Connect CreateIntegrationAssociation(InstanceId=..., IntegrationType='WISDOM_ASSISTANT', IntegrationArn=<assistant ARN>).
3. qconnect CreateAIPrompt(assistantId=A, type='ORCHESTRATION', templateType='TEXT', apiFormat='MESSAGES', modelId=<a model id>, visibilityStatus='PUBLISHED', templateConfiguration={'textFullAIPromptEditTemplateConfiguration': {'text': <prompt>}}).
4. Build a JSON-Schema object whose properties nest 64 levels deep on each of two branches (each level {'type': 'object', 'properties': {...}}, leaves {'type': 'string'}), and a jsonPath '$' + '.'-joined 64 segments totalling exactly 4096 characters.
5. qconnect CreateAIAgent(assistantId=A, name=<unique>, type='ORCHESTRATION', visibilityStatus='SAVED', configuration={'orchestrationAIAgentConfiguration': {'orchestrationAIPromptId': P, 'connectInstanceArn': <instance ARN>, 'toolConfigurations': [{'toolName': 'lookup_ticket', 'toolType': 'RETURN_TO_CONTROL', 'inputSchema': <that schema>, 'overrideInputValues': [{'jsonPath': <the 4096-character path>, 'value': {'constant': {'type': 'STRING', 'value': 'open'}}}]}]}}) -> 400 ValidationException 'input nests deeper than the limit of 127' instead of 200.
6. After the fix, repeat with a 4097-character jsonPath: it must be refused BadRequestException/'Invalid request body' and must not appear in ListAIAgents.
