Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.runtime-command-stream-orders-events-and-reports-exit-status bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.runtime-command-stream-orders-events-and-reports-exit-status|run#13|AssertionError|assert (out, err) == (f"$HOME;{marker}\n", ""), (
Issue-Key: bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected|run#11|AssertionError|assert out == "" and "No space left on device" in err and stop["status"] == "COMPLETED" and (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 6dd5269968de6da05717ffc8f262f2f92ba496e5

# bedrock-agentcore: 2 net-new InvokeAgentRuntimeCommand causes — a command's words are run through an implicit shell instead of exec'd verbatim, and the session-storage 200-level depth cap is refused with ENOENT instead of ENOSPC

> _Note: this issue was identified against the code base at commit `6dd5269968de6da05717ffc8f262f2f92ba496e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntimeCommand

## Description
Two independent net-new root causes in the agent-runtime command path. Both checks have moved PAST the symptom open issue 20261216T200854Z-bedrock-agentcore-10-net-new-runtime-session-and.md describes as its Cause 1 ("the command sandbox has no shell, so every command exits 127"): a shell now exists and commands really run, so these are different causes and the replay report does not mark either check as owned.

Cause 1 of 2: a command is passed to a shell instead of having its words executed directly, so shell metacharacters inside the command are interpreted.
AWS: recorded behavior only — the command submitted in InvokeAgentRuntimeCommandRequestBody.command is executed as a program and its arguments, WITHOUT an implicit shell. A command whose argument contains shell metacharacters (`$HOME`, `;`) therefore reaches the program verbatim: `echo $HOME;<marker>` prints exactly the argument text plus a newline on stdout, writes nothing to stderr, and the stream closes with contentStop {"exitCode": 0, "status": "COMPLETED"}. Shell semantics are available only when the caller asks for them explicitly with `/bin/sh -c '<script>'`, which the same check exercises successfully immediately before this step. (Smithy: InvokeAgentRuntimeCommandRequestBody.command is documented as "The shell command to execute on the agent runtime"; the recording is what fixes the no-implicit-shell behavior. The already-fixed issue 20261205T152459Z-bedrock-agentcore-3-net-new-invokeagentruntimecommand-causes-a.md states the same in its Cause 2 AWS section: "the command's words run WITHOUT an implicit shell (so an argument containing $HOME and ; is echoed verbatim)".)
Emulator: the whole command string is handed to a shell. For `echo $HOME;<marker>` the stream carries stdout `'\n'` (the unset `$HOME` expanded to nothing) and stderr `'sh: <marker>: command not found\n'` (the `;` split the string into a second command). The variable part of that stderr line is the request's own trailing word; the fixed text `sh: ` / `: command not found` is the emulator's shell, not AWS.
Why: a client that passes an argv-style command whose arguments legitimately contain `$`, `;`, `|`, `*` or quotes has those arguments silently expanded, split or globbed — the program receives different arguments than the caller sent, and a caller-controlled string is evaluated as shell code (an injection surface AWS does not expose). Output and exit status of the intended program are lost.
Fix: the run path of the InvokeAgentRuntimeCommand handler (the session command executor it calls) — tokenise body.command into program + arguments and exec it directly, reserving shell evaluation for an explicit `/bin/sh -c` invocation.
Traces: bedrock-agentcore.runtime-command-stream-orders-events-and-reports-exit-status.

Cause 2 of 2: exceeding the session-storage directory-depth bound is refused with the wrong errno.
AWS: recorded behavior only — session storage (the mount under /mnt/ws) holds directories nested 200 levels deep; creating a 201st level is refused BY THE MOUNT with ENOSPC, so `mkdir <mount>/<200 levels>/n` writes `mkdir: cannot create directory '<path>': No space left on device` to stderr, exits non-zero, and the command stream still closes with status COMPLETED. The message is the standard coreutils line: fixed text `mkdir: cannot create directory '` … `': No space left on device`, with the path taken verbatim from the request's command. The 200 levels already created remain readable, the 201st does not exist, and the same 201-level nesting succeeds under the session's own /tmp, so the bound belongs to the session-storage mount only.
Emulator: the 201st level is refused with a different errno — stderr `mkdir: cannot create directory '/mnt/ws/n/n/.../n': No such file or directory` (ENOENT) with {'exitCode': 1, 'status': 'COMPLETED'}.
Why: a client cannot distinguish the storage limit being hit from a mistyped/absent parent path; retry and error-classification logic that keys on "No space left on device" (or on ENOSPC) never fires, and a caller is told its path does not exist when in fact its 200 parent levels do.
Fix: the depth bound of the session-storage mount in the runtime session's filesystem (the component backing /mnt/ws for InvokeAgentRuntimeCommand), which must refuse the 201st level as out of space rather than letting the create fail as a missing path.
Traces: bedrock-agentcore.session-storage-directory-depth-over-200-levels-rejected.

## Evidence
Cause 1 — `AssertionError: a command without a shell printed stdout '\n' and stderr 'sh: 66f2f339ad44: command not found\n'; expected its argument verbatim, '$HOME;66f2f339ad44' and a newline`. The preceding step of the same check — `/bin/sh -c 'printf out-<marker>; printf err-<marker> >&2; exit <code>'` — asserted successfully (stdout, stderr and the real exit code all arrived), so the runtime, the session and the stream framing all work; only the no-implicit-shell rule is inverted. (`<marker>` is that run's random hex; the requirement is that any argument is passed through unexpanded and unsplit.)

Cause 2 — `AssertionError: mkdir of level 201 under the mount ended ('', "mkdir: cannot create directory '/mnt/ws/n/n/.../n': No such file or directory\n", {'exitCode': 1, 'status': 'COMPLETED'}), expected a non-zero exit with 'No space left on device' on stderr`. The `mkdir -p` of the first 200 levels under the mount asserted successfully in the same check, so the depth cap itself is the only thing diverging.

## Steps to Reproduce
Setup (both causes): put a minimal agent package in S3, create an execution role bedrock-agentcore.amazonaws.com can assume, CreateAgentRuntime with agentRuntimeArtifact.codeConfiguration (PYTHON_3_13, entryPoint ["agent.py"]), networkMode PUBLIC, serverProtocol HTTP, and poll GetAgentRuntime until READY. Use one runtimeSessionId (33..256 chars) with accept=application/vnd.amazon.eventstream.

Cause 1: InvokeAgentRuntimeCommand with body={"command": "echo $HOME;<marker>", "timeout": 60} and read every chunk event. Expect stdout exactly "$HOME;<marker>\n", stderr empty, contentStop {"exitCode": 0, "status": "COMPLETED"}; observe stdout "\n" and stderr "sh: <marker>: command not found\n". Contrast: body={"command": "/bin/sh -c 'printf out-X; printf err-X >&2; exit 7'"} must still interpret the script (it does).

Cause 2: on a runtime with session storage mounted at /mnt/ws, run `/bin/sh -c 'mkdir -p /mnt/ws/n/n/.../n'` with 200 levels (succeeds), then `/bin/sh -c 'mkdir /mnt/ws/n/.../n/n'` for the 201st level. Expect a non-zero exit with stderr "mkdir: cannot create directory '<path>': No space left on device" and status COMPLETED; observe "... : No such file or directory". Then `test -d` the 200th level and `test ! -e` the 201st, and repeat the 201-level `mkdir -p` under /tmp, which must succeed.
