Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 57e9e1c0b3e644788e961a0a48de5cd674ea845b

# TOKEN_SEPARATOR's doc states the FIRST ':' of a token ends its scope, which is false for the three listings whose own scope() embeds an ARN — and is the opposite of what token_key 40 lines below it does

_Filed: 2026-12-27T19:37:03Z_
_Operation: ListPolicyVersions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `57e9e1c0b3e644788e961a0a48de5cd674ea845b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` builds every `NextToken` of this service in one place (`listing_token`) and reads every one back in one place (`token_key`). The constant that joins the two halves, `TOKEN_SEPARATOR`, carries the crate's only statement of HOW a token is split back apart, and that statement is wrong twice over.

1. It states a reading rule — "It is the FIRST such character of a token that ends the scope, and the key keeps every later one" — that no code in the crate implements. `TOKEN_SEPARATOR` is referenced exactly once in the whole crate, in `listing_token`, where it is WRITTEN; nothing ever splits a token on it. `token_key` instead strips the whole rendered `"<scope>:"` prefix and says so in its own comment: "The scope is matched as a WHOLE: a key can carry an ARN, whose own separators are no part of this grammar." The two sentences are 40 lines apart in one module and describe incompatible grammars.

2. The rule the constant states cannot read three of this service's six listings at all. `Listing::scope()` formats an ARN INTO the scope for `Sessions` (`sessions/{approval_team_arn}`), `ResourcePolicies` (`resource-policies/{resource_arn}`) and `PolicyVersions` (`policy-versions/{policy_arn}`). In a token of any of those, the first `':'` falls inside the scope's own ARN (`policy-versions/arn:` …), not at the end of the scope: applying the stated rule literally would read `ListPolicyVersions`' scope as `policy-versions/arn` and its key as `<partition>:mpa:::aws:policy/<Cat>/<Name>:<version>`, which `canonical_key::<i32>` would then refuse as a foreign token. The code is right and the doc is wrong.

3. The clause the doc offers as its justification is attached to the wrong half of the token: "so a key that is itself an ARN travels whole". The only listing whose KEY is an ARN is `Policies` (`page_after_key` renders the map key, a policy ARN) — and that listing's scope is the colon-free literal `"policies"`, the one case where the first-colon rule happens to work. The three listings that really do carry an ARN carry it in the SCOPE, which is the case the doc's rule breaks on and the case `token_key`'s whole-scope match exists for.

Nothing diverges on the wire today: `token_key` matches the whole scope, so every token this service issues reads back correctly. The defect is that the one place the token grammar's reading rule is STATED contradicts the one place it is implemented, for the majority of this service's listings. A maintainer adding a listing — or changing a `scope()` to embed another ARN — reads the constant's rule as the invariant and has no way to tell from it that the separator is write-only. Filed against `ListPolicyVersions` because its scope is built from a policy ARN whose pattern (`^arn:.{1,63}:mpa:::aws:policy/...`) guarantees several colons inside the scope, while its token key is a bare integer, so it is the listing on which both halves of the doc's claim are false.

## Evidence

The reading rule the constant states, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:600`:

```
600 /// What separates a token's scope from the key it names. It is the FIRST such character
601 /// of a token that ends the scope, and the key keeps every later one, so a key that is
602 /// itself an ARN travels whole.
603 const TOKEN_SEPARATOR: char = ':';
```

The only reference to it in the crate — it is WRITTEN, never read back (`grep -n TOKEN_SEPARATOR` over the crate returns exactly these two lines), `state.rs:620`:

```
620 #[must_use]
621 pub fn listing_token(listing: Listing<'_>, key: &str) -> String {
622     format!("{}{TOKEN_SEPARATOR}{key}", listing.scope())
623 }
```

The other side — the one place a token IS read back says the opposite, `state.rs:643`:

```
643     // The scope is matched as a WHOLE: a key can carry an ARN, whose own separators are
644     // no part of this grammar.
645     let key = token
646         .strip_prefix(&listing_token(listing, ""))
647         .ok_or_else(foreign_next_token)?;
```

The scopes that make the stated rule false — three of the six put an ARN in front of the separator, `state.rs:586`:

```
586     fn scope(self) -> String {
587         match self {
588             Self::ApprovalTeams => "approval-teams".to_string(),
589             Self::IdentitySources => "identity-sources".to_string(),
590             Self::Sessions { approval_team_arn } => format!("sessions/{approval_team_arn}"),
591             Self::ResourcePolicies { resource_arn } => {
592                 format!("resource-policies/{resource_arn}")
593             }
594             Self::Policies => "policies".to_string(),
595             Self::PolicyVersions { policy_arn } => format!("policy-versions/{policy_arn}"),
596         }
597     }
```

The ARN that scope embeds for this operation is guaranteed to carry colons by the member's own modelled pattern, `smithy_query(query="operation",operation="ListPolicyVersions")`: `"PolicyArn": {"target": "UnqualifiedPolicyArn", ... "pattern": "^arn:.{1,63}:mpa:::aws:policy/[a-zA-Z0-9_\\.-]{1,1023}/[a-zA-Z0-9_\\.-]{1,1023}$"}` — and the handler hands exactly that member to the listing, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_policy_versions.rs:201`:

```
201         let listing = crate::state::Listing::PolicyVersions {
202             policy_arn: &input.policy_arn,
203         };
...
214         let after = crate::state::token_map_key::<i32>(listing, input.next_token.as_deref())
215             .map_err(ListPolicyVersionsErrorModeled::ValidationException)?;
```

so this listing's KEY is an `i32`, not an ARN — the doc's justifying clause ("so a key that is itself an ARN travels whole") describes only `Listing::Policies`, whose scope is the colon-free `"policies"` (`state.rs:594`) and whose key is the policy ARN rendered by `page_after_key` (`state.rs:855`: `|(key, _)| listing_token(listing, &key.to_string())`).

Test coverage the fix must leave untouched: `tests/all/pagination_token_spelling.rs`, `tests/all/pagination_token_provenance.rs`, `tests/all/key_token_pagination.rs`, `tests/all/seq_token_pagination.rs` and `tests/all/filtered_listing_pagination.rs` all resume from the token a previous page returned (they treat it as opaque) and pin the refusal of respelled and foreign tokens; correcting the constant's doc to the whole-scope rule `token_key` implements changes no token, no response and no assertion.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs` at line 600 and read TOKEN_SEPARATOR's doc: "It is the FIRST such character of a token that ends the scope, and the key keeps every later one, so a key that is itself an ARN travels whole."
2. Grep the crate for `TOKEN_SEPARATOR`: it occurs twice — the declaration at state.rs:603 and the single write site in `listing_token` at state.rs:622. No code splits a token on it.
3. Read `token_key` at state.rs:636-648: it strips the whole `listing_token(listing, "")` prefix and its own comment at state.rs:643-644 says "The scope is matched as a WHOLE: a key can carry an ARN, whose own separators are no part of this grammar" — the opposite grammar from the one stated 40 lines above.
4. Read `Listing::scope()` at state.rs:586-597: `Sessions`, `ResourcePolicies` and `PolicyVersions` format an ARN into the scope, so in a token of any of those the FIRST ':' lies inside the scope.
5. Take a real `ListPolicyVersions` token — `policy-versions/arn:aws:mpa:::aws:policy/<Category>/<Name>:1` — and apply the stated rule: the scope reads `policy-versions/arn` and the key reads `aws:mpa:::aws:policy/<Category>/<Name>:1`, which `canonical_key::<i32>` (state.rs:682) would refuse as a foreign token. The handler nevertheless resumes from it, because `token_key` matched the whole scope.
6. Confirm the justifying clause is attached to the wrong half: the only listing whose key is an ARN is `Listing::Policies` (state.rs:594, key rendered at state.rs:855), whose scope carries no colon at all.
