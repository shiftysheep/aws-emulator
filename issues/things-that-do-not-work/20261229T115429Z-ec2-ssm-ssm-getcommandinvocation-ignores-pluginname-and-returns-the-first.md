Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.send-command-string-parameter-given-two-values-rejected-while-a-string-list-takes-many
Issue-Key: ec2__ssm.send-command-string-parameter-given-two-values-rejected-while-a-string-list-takes-many|run#22|AssertionError|assert inv["StandardOutputContent"] == want, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# ssm: GetCommandInvocation ignores PluginName and returns the first step's output for every plugin

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCommandInvocation

## Description
Cause 1 of 1: the per-plugin invocation read is not scoped to the requested PluginName.

AWS: GetCommandInvocation(CommandId, InstanceId, PluginName=<step>) returns the output of THAT step of a multi-step schemaVersion 2.2 document — StandardOutputContent is the stdout of the named plugin only, and the response echoes the requested PluginName. Smithy (com-amazonaws-ssm): GetCommandInvocation input member `PluginName` (CommandPluginName, @length min 4) and the output member `PluginName`; a name that is not a plugin of the command is refused with `InvalidPluginName` (client, HTTP 400). So each plugin name selects exactly one step's output.
Emulator: for a two-step document (step `label` running `echo label={{label}}`, step `steps` running the StringList `{{steps}}`), reading PluginName='steps' returns the `label` step's stdout: `'label=w<...>\n'` where the expected content is the two StringList commands' output `'<mark1>\n<mark2>\n'`. Both plugin reads report Status Success, so the step statuses are right and only the content selection is wrong.
Why: a client that fans out a document into named steps and reads each step's output back gets the first step's bytes for every step. Any assertion on a later step silently compares against the wrong data: a failing step can read as the successful first one, and output-driven control flow (parsing a step's stdout) is simply wrong. It also means a document's later steps may not be running at all, since their output is never observable.
Fix: the PluginName selection in the SSM GetCommandInvocation handler (and the per-plugin output the Run Command engine records for each mainStep), so each plugin's stdout/stderr is stored and returned under its own name.
Traces: ec2__ssm.send-command-string-parameter-given-two-values-rejected-while-a-string-list-takes-many.

## Evidence
Expected for PluginName='steps': StandardOutputContent `'<mark1>\n<mark2>\n'` (the two StringList commands' echoes).
Actual: `step 'steps' printed 'label=wee8947c575\n', expected 'm039a4a11e2\nm8a4d5c285b\n'` — i.e. the stdout of the preceding 'label' step. The earlier legs of the same check (the InvalidParameters refusal for a String parameter given two values, and the accepted single-value send) passed, so only the per-plugin output read diverges.

## Steps to Reproduce
1. ssm:CreateDocument a schemaVersion 2.2 Command document with parameters {label: String, steps: StringList} and two mainSteps: `label` running `echo label={{label}}`, and `steps` running `{{steps}}`.
2. Launch a managed node and wait for it to be Online.
3. ssm:SendCommand with Parameters={'label': ['<word>'], 'steps': ['echo <m1>', 'echo <m2>']}.
4. ssm:GetCommandInvocation(CommandId, InstanceId, PluginName='label') and then PluginName='steps'. AWS returns `label=<word>` for the first and `<m1>\n<m2>` for the second; the emulator returns `label=<word>` for both.
