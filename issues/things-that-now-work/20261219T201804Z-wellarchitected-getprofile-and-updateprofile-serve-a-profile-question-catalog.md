Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-profile-workload-association-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-profile-workload-association-lifecycle wellarchitected-profile-from-template-shares-and-deletion wellarchitected-tool-profile-lifecycle wellarchitected-workload-profile-version-upgrade
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].MaxSelectedChoices
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceId
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceTitle
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionTitle
Issue-Key: wellarchitected|UpdateProfile|2xx->2xx|$.Profile.ProfileQuestions[*]
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2

# GetProfile and UpdateProfile serve a profile question catalog that diverges from AWS's

## Resolution

Two faults, one in the projection and one in the catalog data.

* `Profile$ProfileQuestions` reported a row for EVERY question the published template asks, where
  the service reports the questions the profile holds an ANSWER to: `state/profiles.rs::
  profile_questions_of` now emits one row per answered question, in the published order, and none
  for a question nothing has answered (a question answered by selecting none of its choices is
  still a row, with an empty selection). That closes causes 2 and 4 (the invented extra row at
  `ProfileQuestions[4]` on `GetProfile` and on the `UpdateProfile` echo) and the row positions
  causes 3 and 5 report.
* The catalog in `state/profile_template.rs`: the question about the business value the workloads
  represent now publishes the `value-…` choices under their published titles; the question about
  the workloads' architectural and operational lifecycle phase is published third, under its
  published title and asking for exactly one of the phases it offers; the question about the type
  of organization is published last and is the one a create may leave unanswered; and the
  cloud-adoption choices carry the AWS Cloud Adoption Framework's own wording for each phase.

RESIDUE, for whoever picks the remaining keys up: `ProfileQuestions[*].QuestionDescription`,
`[*].QuestionChoices[*].ChoiceDescription` and the labels of the lifecycle phases are long-form
published PROSE. A wire replay withholds the recorded value, nothing in this checkout carries that
text, and so the emulator still answers its own wording for them (the module documents which
wording is the service's and which is this emulator's). Everything about the catalog that is
structure — which questions, in which order, with which ids, bounds and selection semantics — is
pinned by `tests/all/profile_answers_reported.rs`, `tests/all/published_profile_questions.rs` and
`tests/all/profile_multi_choice_revisions.rs`, so closing the residue is a data edit in one table.

> _Note: this issue was identified against the code base at commit `d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProfile

## Description
The emulator keeps its own hard-coded catalog of Well-Architected profile questions, and that catalog does not match the one AWS publishes: question ids, choice ids, choice titles, question titles and the long-form QuestionDescription/ChoiceDescription prose differ, and it carries one extra question that AWS's profile does not contain. Because every profile-returning operation (GetProfile, UpdateProfile, CreateProfile from template) renders the same catalog, the divergence shows up on five different fixtures. This bundle has 5 causes; all five must be closed.

Cause 1 of 5 — GetProfile renders truncated question and choice prose (fixture wellarchitected-profile-workload-association-lifecycle, step task#5).
AWS: Smithy: GetProfile -> Profile.ProfileQuestions: list<ProfileQuestion>; ProfileQuestion.QuestionDescription @length 1..1024, ProfileChoice.ChoiceDescription @length 1..1024. The model does not enumerate the catalog's text, so this is recorded behavior only: the recording shows AWS returning the full published description for question 'org-cloud-adoption-phase' (the paragraph that begins "Consider your organization's experience and education about cloud best practices." and continues through "...The AWS Cloud Adoption Framework (AWS CAF) provides additional details to help you better determine your current phase of adoption. (Select the best option.)") and the full published ChoiceDescription for each of its choices (e.g. 'adoption-envision' -> the "The Envision phase focuses on demonstrating how the cloud will help accelerate your business outcomes..." paragraph).
Emulator: returns the same question ids but with the body of the prose removed — QuestionDescription for 'org-cloud-adoption-phase' collapses to "Consider your organization's experience and education about cloud best practices. The AWS Cloud Adoption Framework (AWS CAF) provides additional details to help you better determine your current phase of adoption. (Select the best option.)", and every ChoiceDescription under questions 0..3 is similarly shortened. The divergence also reports differing ChoiceId/ChoiceTitle for questions 1, 2 and 3 and a differing MaxSelectedChoices on question 3.
Why: a console or client that renders the profile questionnaire shows the operator different guidance text, different choice labels and — because the choice ids differ — cannot submit the selections AWS accepts.
Fix: the profile-question catalog data the wellarchitected ops crate seeds, consumed by the GetProfile handler's Profile serializer.

Cause 2 of 5 — GetProfile emits an extra fifth profile question (fixture wellarchitected-profile-from-template-shares-and-deletion, step task#3).
AWS: recorded behavior only: the recording's Profile.ProfileQuestions contains exactly four questions and has no index [4].
Emulator: adds a fifth question 'profile-workload-lifecycle' ("Which of the following describe the workloads this profile is used to review...", MinSelectedChoices 1 / MaxSelectedChoices 3) that is not part of AWS's catalog.
Why: a client that iterates ProfileQuestions prompts for a question AWS never asks, and a client that validates the questionnaire against AWS's shape sees an unknown question id.
Fix: same profile-question catalog data; the extra entry must be removed.

Cause 3 of 5 — GetProfile's 'profile-industry' question carries the wrong choices (fixture wellarchitected-tool-profile-lifecycle, step task#4).
AWS: recorded behavior only: ProfileQuestions[3] is question 'profile-industry' whose choices are the industry set the recording shows (ChoiceIds including 'financial-services', 'healthcare-and-life-sciences', 'retail-and-consumer-goods', ...).
Emulator: ProfileQuestions[3] is missing that question entirely as recorded — the emulator's index [3] is a different question with different ChoiceIds and ChoiceTitles.
Why: a profile created against AWS's 'profile-industry' choice ids cannot be read back or re-submitted through the emulator.
Fix: same profile-question catalog data and the ordering of questions the GetProfile handler returns.

Cause 4 of 5 — UpdateProfile's echoed profile carries the extra fifth question (fixture wellarchitected-workload-profile-version-upgrade, step task#5).
AWS: Smithy: UpdateProfile http PATCH /profiles/{ProfileArn}, code 200, output Profile. Recorded behavior only for the catalog: the echoed Profile.ProfileQuestions has four entries.
Emulator: the 200 echo includes the same invented 'profile-workload-lifecycle' question at index [4].
Why: the response a client caches after an update does not match what AWS would return, so a subsequent diff or optimistic-concurrency check against the cached profile fails.
Fix: the UpdateProfile handler's Profile serializer, sharing the catalog fixed in cause 2.

Cause 5 of 5 — GetProfile after a profile-version upgrade serves wholly different questions (fixture wellarchitected-workload-profile-version-upgrade, step task#6).
AWS: recorded behavior only: ProfileQuestions[1] is the workload-value question whose choices are 'value-external-strategic' / 'value-internal-strategic' / 'value-internal-business' / 'value-general-use' / 'value-experiment-test' with titles such as 'Business-Critical Workloads' and 'Strategic External-facing Workloads'; ProfileQuestions[2] is titled 'What is the current architectural and operational lifecycle phase of the workloads in this profile?'.
Emulator: ProfileQuestions[1] carries business-priority choices instead ('operational-resilience', 'security-and-compliance', 'speed-to-market', 'performance-at-scale', 'environmental-impact', titles 'Reduce cost', 'Improve operational resilience', ...), and ProfileQuestions[2] is titled 'Which industry type best describes your organization?'. Questions 3 and 4 diverge as in causes 2 and 3.
Why: the questionnaire is a different questionnaire; selections made against AWS's ids are unrecognised and the profile cannot be round-tripped.
Fix: same profile-question catalog data in the wellarchitected ops crate.

Related but not the same: open issue 20261217T021345Z-wellarchitected-getprofiletemplate-serves-a-profile-template-without-the-published.md covers GetProfileTemplate serving no TemplateQuestions at all; it does not cover the content of the questions GetProfile/UpdateProfile do serve, which is what this issue is about.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (wire fixtures, all status 200 on both sides):
- wellarchitected-profile-workload-association-lifecycle#task#5 GetProfile: $.Profile.ProfileQuestions[0].QuestionDescription value_mismatch (expected the full published paragraph, got the shortened two-sentence form); ~75 further diverging keys under ProfileQuestions[0..4] (ChoiceDescription, ChoiceId, ChoiceTitle, QuestionTitle, MaxSelectedChoices).
- wellarchitected-profile-from-template-shares-and-deletion#task#3 GetProfile: $.Profile.ProfileQuestions[4] extra (expected None, got question 'profile-workload-lifecycle').
- wellarchitected-tool-profile-lifecycle#task#4 GetProfile: $.Profile.ProfileQuestions[3] missing (expected question 'profile-industry' with choices 'financial-services'/'healthcare-and-life-sciences'/'retail-and-consumer-goods'/...).
- wellarchitected-workload-profile-version-upgrade#task#5 UpdateProfile: $.Profile.ProfileQuestions[4] extra (expected None, got 'profile-workload-lifecycle').
- wellarchitected-workload-profile-version-upgrade#task#6 GetProfile: $.Profile.ProfileQuestions[1].QuestionChoices[0].ChoiceTitle value_mismatch (expected 'Business-Critical Workloads', got 'Reduce cost'); [1].QuestionChoices[1].ChoiceId (expected 'value-external-strategic', got 'operational-resilience'); [2].QuestionTitle (expected 'What is the current architectural and operational lifecycle phase of the workloads in this profile?', got 'Which industry type best describes your organization?'); 40+ further keys.
Model consulted: Smithy Profile/ProfileQuestion/ProfileChoice shapes (QuestionDescription @length 1..1024, ChoiceId @length 1..64), GetProfile and UpdateProfile operations.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture wellarchitected-profile-workload-association-lifecycle step task#5: GET /profiles/{ProfileArn} and compare Profile.ProfileQuestions against the recorded response.
3. Repeat for wellarchitected-profile-from-template-shares-and-deletion#task#3, wellarchitected-tool-profile-lifecycle#task#4, wellarchitected-workload-profile-version-upgrade#task#5 (PATCH /profiles/{ProfileArn}) and #task#6.
