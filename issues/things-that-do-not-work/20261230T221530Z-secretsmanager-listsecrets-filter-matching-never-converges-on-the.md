Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively|_poll#14|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: a658f7798e34e43b7f94d0ff8b90168c913a6326

# secretsmanager: ListSecrets filter matching never converges on the documented result for the description/all keys — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `a658f7798e34e43b7f94d0ff8b90168c913a6326`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSecrets

## Description
Cause 1 of 1: ListSecrets does not answer the documented result set for the `description` and `all` filter keys, so a client that polls for the documented answer never sees it.

Failing check ids for this cause: secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively

AWS: `Filter$Key` in this service's Smithy model (services/service-com-amazonaws-secretsmanager-secretsmanager/smithy-model/com-amazonaws-secretsmanager-secretsmanager.json) enumerates FilterNameStringType = description | name | tag-key | tag-value | primary-region | owning-service | all and documents, verbatim: "description: Prefix match, not case-sensitive", "name: Prefix match, case-sensitive", "tag-key: Prefix match, case-sensitive", "tag-value: Prefix match, case-sensitive", and "all: Breaks the filter value string into words and then searches all attributes for matches. Not case-sensitive." So `all` is a WORD-based search — the value is split into words, every word has to be found, and a word is found as a case-insensitive match against an attribute (its name, description, tag keys and tag values), matching at a word boundary the way every other key of this filter matches; `description` is a case-insensitive prefix match that reaches the words of the description, not only its first character run; and `name` stays case-sensitive. ListSecrets returns HTTP 200 for every one of these; no error is involved. The suite's recording exercises eleven of these cases in one call sequence (description first word as written / lower-cased / a later word / an upper-cased later word / a word prefix; all on a description word, on an upper-cased description word, on a tag value, on a tag key, on a prefix of a description word that is also a prefix of a tag value, and on a name word) plus the two negative cases (an `all` value whose two words no single secret carries must select nothing, and a `name` value differing only in case must select nothing).

Emulator: the check never reaches a verdict — it is killed at the 60 s per-check budget ("Error: Check timed out after 60.0s"), because it polls ListSecrets for the documented result set and at least one of the thirteen cases never converges. Every call returns 200 with a secret list; the list is simply not the set the filter names, and no amount of re-polling changes it, so the bounded poll runs out. Nothing in the recording is slow: the scenario is three CreateSecret calls followed by paginated ListSecrets reads.

Hypothesis (not stated by the model or the recording): the `all` key is implemented as unanchored substring containment rather than the documented word search — `matches_filter_value`'s "all" arm tests each searched word with `contains_ignoring_case`, which matches at ANY byte offset of an attribute, so a searched word that occurs INSIDE a word of a secret's name, description or tag text selects a secret the filter does not name. Any over-selection of that kind makes a positive case's expected set unreachable forever, which is exactly the non-convergence observed. The `description` arm (`matches_text`) and the tag/name/primary-region/owning-service arms use prefix matching and look consistent with the model; `all` is the one arm that does not.

Why: a client that filters secrets through ListSecrets gets a result set that is not the one the documented filter semantics define — extra secrets for an `all` search whose value happens to appear inside a generated name, a tag value or a word of a description. Code that enumerates "the secrets matching this search" (an inventory sweep, a console-style search box, a rotation or tagging job scoped by filter) acts on secrets the caller never selected, and any client that waits for the documented set to appear (ListSecrets is eventually consistent, so waiting is the documented pattern) hangs instead of ever agreeing with AWS.

Fix: the ListSecrets filter matching — the shared filter predicate in this service's state, which the handler calls per secret, and the `all` arm's word search in particular. It must break the filter value into words and find each word as a case-insensitive match anchored at a word boundary of one of the searchable attributes (name, Region, description, owning service, tag keys, tag values), the same unit the other keys' prefix matching uses, rather than at an arbitrary offset inside a word; the `description` key must stay a case-insensitive prefix match over the description and its words, and `name`/`tag-key`/`tag-value`/`primary-region`/`owning-service` must stay case-sensitive prefix matches. BatchGetSecretValue shares the same `Filter` shape and the same predicate, so it has to move with it.

Traces: services/service-com-amazonaws-secretsmanager-secretsmanager/src/ops/list_secrets.rs:210-215 (the per-secret filter application) and services/service-com-amazonaws-secretsmanager-secretsmanager/src/state.rs:1636-1796 (matches_filter, matches_filter_value, matches_text, words, searchable_attributes, contains_ignoring_case).

No open issue covers this: list_existing_issues shows no ListSecrets or filter-matching issue for secretsmanager (the nearest open secretsmanager issues, 20261229T171944Z-secretsmanager-2-net-new-causes-a-kmskeyid-change.md and 20261229T160451Z-kms-secretsmanager-...-getsecretvalue-denies-an.md, are about KMS-key authorization on GetSecretValue and do not touch ListSecrets filters).

## Evidence
Behavioral suite, service heading `### secretsmanager`:

  [mismatch] secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively
  Error: Check timed out after 60.0s

Expected (AWS, per Filter$Key in the Smithy model): with three secrets created under one unique name prefix — one with Description "Payment gateway credentials" and a tag <prefix>-tier=web, one with Description "reporting Database login" and no extra tag, one with no description and a tag <prefix>-tier=data — every ListSecrets call returns 200 and the filter selects exactly:
  description=Payment -> the first secret; description=payment -> the first; description=gateway -> the first; description=DATABASE -> the second; description=cred -> the first;
  all=gateway -> the first; all=GATEWAY -> the first; all=web -> the first; all=<prefix>-tier -> the first and the third; all=data -> the second and the third; all=db -> the third;
  all='payment login' -> none (its words are ANDed and no secret carries both); description=Payment AND name=<PREFIX uppercased> -> none (name is case-sensitive).

Actual (emulator): the calls all return 200, but the selected set never becomes the documented one for at least one of those cases, so the check's bounded poll for the documented set never terminates and the check is killed at the 60 s budget without reaching a verdict. The fixed text of the names/descriptions/tag keys above is the scenario's shape; the concrete prefix, the unique suffix and the Region are per-run values and are not part of the requirement.

## Steps to Reproduce
1. CreateSecret three secrets sharing one unique name prefix P: P-app-1 with Description "Payment gateway credentials" and tags {sim2real=<check>, P-tier=web}; P-app-2 with Description "reporting Database login" and tag {sim2real=<check>}; P-db-1 with no Description and tags {sim2real=<check>, P-tier=data}.
2. Call ListSecrets with Filters=[{Key: name, Values: [P]}] and confirm all three are returned.
3. For each case, call ListSecrets with Filters=[{Key: name, Values: [P]}, {Key: <key>, Values: [<value>]}] and compare the returned Name set with the expected set listed in the evidence — in particular all=db (must select only P-db-1), all=data (only P-app-2 and P-db-1), all=web (only P-app-1) and all=<P>-tier (only P-app-1 and P-db-1).
4. Call ListSecrets with Filters=[{Key: name, Values: [P]}, {Key: all, Values: ["payment login"]}] — must return an empty SecretList.
5. Call ListSecrets with Filters=[{Key: description, Values: ["Payment"]}, {Key: name, Values: [P uppercased]}] — must return an empty SecretList.
6. Re-replay secretsmanager.list-secrets-description-and-all-filters-match-words-case-insensitively; it must reach a verdict well inside the 60 s budget instead of polling to the cap.
