Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-runtime.code-hook-that-raises-fails-the-turn-and-get-session-keeps-the-prior-state-rejected
Issue-Key: lambda__lexv2-runtime.code-hook-that-raises-fails-the-turn-and-get-session-keeps-the-prior-state-rejected|run#38|AssertionError|assert (code, message) == ("DependencyFailedException", expected), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda__lexv2-runtime: the DependencyFailedException raised when a code hook throws carries an emulator-authored sentence instead of AWS's wording

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
Cause 1 of 1: a turn whose Lambda dialog code hook raises is correctly refused DependencyFailedException, but the message text diverges.
AWS: recorded behavior only for the message (the Smithy model declares the error shape but not its text). A RecognizeText turn whose code hook ends in an error is refused with DependencyFailedException whose message is AWS's fixed code-hook-failure sentence with the hook's function ARN as its only variable part (taken from the bot alias's code-hook configuration); the session keeps the state it had before the turn.
Emulator: the refusal code is right but the message is 'The Lambda function <function-arn> ended its run in an error.' — an emulator-authored sentence, so the check's exact-message comparison fails.
Why: a client that keys retry or user-facing text off the DependencyFailedException message (the only place the failure is explained) gets different prose than AWS sends, and fixtures recorded against AWS do not match.
Fix: the DependencyFailedException message produced by the lexv2-runtime code-hook invocation path — render AWS's wording with the hook ARN substituted.
Traces: lambda__lexv2-runtime.code-hook-that-raises-fails-the-turn-and-get-session-keeps-the-prior-state-rejected.

## Evidence
AssertionError: a turn whose hook raised was refused with ('DependencyFailedException', 'The Lambda function arn:aws:lambda:<region>:<account>:function:<fn> ended its run in an error.') — the code matches, the message does not. The fixed part of the expected message is AWS's code-hook-failure sentence; the only variable part is the hook function ARN.

## Steps to Reproduce
1. Build a Lex V2 bot with a Lambda dialog code hook whose handler raises.
2. Call RecognizeText on a turn that triggers the hook.
3. Compare the DependencyFailedException message with AWS's recorded text, then GetSession and confirm the prior state is kept.
