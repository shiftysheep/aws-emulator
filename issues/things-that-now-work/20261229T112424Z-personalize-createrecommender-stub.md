Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.recommender-recipe-of-another-domain-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.recommender-recipe-of-another-domain-rejected|run#42|AssertionError|assert got == ("InvalidInputException",
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# Implement personalize CreateRecommender: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecommender

## Description
`CreateRecommender` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_recommender.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateRecommender` call, so each one unblocks only when `CreateRecommender` works: `personalize.recommender-recipe-of-another-domain-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_recommender.rs`. Replaying the corpus, the emulator refused the `CreateRecommender` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_personalize_recommender_recipe_of_another_domain_rejected.py", line 217, in run
    assert got == ("InvalidInputException",
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a recommender on a group with no imported interactions answered ('NotImplemented', 'operation CreateRecommender is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the personalize emulator
Call CreateRecommender and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
