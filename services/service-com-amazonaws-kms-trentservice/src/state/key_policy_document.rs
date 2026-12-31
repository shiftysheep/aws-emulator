// SPDX-License-Identifier: CC0-1.0

//! Which key policy documents KMS accepts, and the one rendering a key holds its policy
//! in: the default document `CreateKey` attaches when a request carries none, the quota's
//! own bound, and the reading every operation that attaches a key policy judges a
//! submitted document by.
//!
//! One concern of [`super`]'s store, in its own file: everything here is reached as
//! `crate::state::…`, because the parent re-exports it.

use super::*;

/// AWS's default key policy, which "gives the Amazon Web Services account that owns
/// the KMS key permission to use it in all cryptographic operations"
/// (`smithy_query(query="doc",shape="CreateKeyRequest",member="Policy")`). Used
/// when `CreateKey` is given no `Policy`.
///
/// The document is written out and then rendered ([`attached_key_policy`]) rather than
/// built as a parsed value: a value's members would be re-ordered by whatever map
/// `serde_json` was built with, and this document's elements are written in the order
/// the default policy declares them.
pub fn default_key_policy() -> String {
    // `arn:aws:iam::<account>:root` — IAM is global, so the Region segment of the
    // principal's ARN is empty. Written as a JSON string literal, so a principal
    // needing an escape carries one.
    let root = ::serde_json::Value::String(::engine::emulator_arn("iam", "", "root"));
    // The current policy language version, the first of the two the IAM policy
    // reference documents (`::service_common::iam_policy::POLICY_VERSIONS`).
    let version = ::service_common::iam_policy::POLICY_VERSIONS[0];
    attached_key_policy(&format!(
        "{{\"Version\":\"{version}\",\"Id\":\"{DEFAULT_KEY_POLICY_ID}\",\"Statement\":\
         [{{\"Sid\":\"{DEFAULT_KEY_POLICY_SID}\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":{root}}},\"Action\":\"kms:*\",\"Resource\":\"*\"}}]}}"
    ))
}

/// The `Id` of the default key policy, as AWS's own default document declares it.
const DEFAULT_KEY_POLICY_ID: &str = "key-default-1";

/// The `Sid` of the one statement of the default key policy, as AWS's own default
/// document declares it: the statement that gives the account that owns the key
/// permission to use it.
const DEFAULT_KEY_POLICY_SID: &str = "Enable IAM User Permissions";

/// A key policy document in the layout KMS REPORTS it in, which is the layout a key
/// holds it in: the canonical rendering of an IAM policy document
/// ([`::service_common::iam_policy::canonical_document`]), shared with every other
/// emulated service that attaches one.
///
/// KMS does not serve the caller's bytes back: it parses the document a request carries
/// and re-serializes it, so `GetKeyPolicy` answers the same text whatever layout the
/// document was submitted in, and a caller that re-attaches what it read reads the same
/// text again. Applied wherever a policy is attached — `CreateKey`, `PutKeyPolicy`,
/// `ReplicateKey` and the default document above — so no path stores a document in any
/// other layout, and every reader of [`Cmk::policy`] reports the one rendering.
///
/// Text that is not a document KMS would accept is rendered as it came; which documents
/// are acceptable is [`judge_key_policy`]'s reading, and it runs before this.
pub fn attached_key_policy(policy: &str) -> String {
    ::service_common::iam_policy::canonical_document(policy)
}

/// The only key policy name KMS serves: "If no policy name is specified, the
/// default value is `default`. The only valid name is `default`"
/// (`smithy_query(query="doc",shape="GetKeyPolicyRequest",member="PolicyName")`).
/// A request that omits `PolicyName` names this one, and a request naming anything
/// else names a policy no key has.
pub const KEY_POLICY_NAME_DEFAULT: &str = "default";

/// The largest key policy document a key holds: KMS's published resource quota
/// "Key policy document size: 32 KB" (Quotas in the Key Management Service
/// Developer Guide, which the modelled `LimitExceededException` — "a length
/// constraint or quota was exceeded" — points at). It is what "if the key policy
/// exceeds the length constraint, KMS returns a `LimitExceededException`"
/// (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`) is
/// measured against here: the modelled `@length(1..131072)` is refused by the
/// boundary validator before any handler runs, so the quota is the bound a handler
/// still gets to enforce — and it is also what bounds how far one request can grow
/// this store.
///
/// In CHARACTERS, which is the unit the refusal states and the unit the quota is
/// counted in ([`super::measured_key_policy_characters`]).
pub const MAX_KEY_POLICY_CHARACTERS: usize = 32 * 1024;

/// Whether `policy` is a key policy document KMS would accept.
///
/// The criteria are the `Policy` member's own
/// (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`, which
/// `CreateKeyRequest` and `ReplicateKeyRequest` repeat verbatim), so ONE function
/// judges a key policy wherever a request carries one:
///
/// * it is an IAM JSON policy document — a JSON object carrying a `Statement`,
///   either one statement object or a non-empty list of them, each with an `Effect`
///   of `Allow` or `Deny`, naming only member names the language defines, declaring
///   (where it declares a `Version` at all) one of the versions the language defines, and
///   declaring in each element only values the language can read: actions and condition
///   keys prefaced by the vendor whose action or key each is, and resources named by their
///   ARN or by the wildcard;
/// * "each statement in the key policy must contain one or more principals", which
///   is the criterion that separates a KEY policy from an identity policy;
/// * a statement that holds its grant under a `Condition` states comparisons the policy
///   language can perform ([`states_readable_conditions`]).
///
/// The first criterion is the tree's one reading of the resource-policy grammar
/// (`::service_common::iam_policy::resource_policy_defect`), so a document KMS reads is a
/// document every other emulated service that attaches a resource policy reads — with the
/// ONE clause KMS's own documentation exempts left out, below.
///
/// What it deliberately does NOT refuse is a statement missing `Action` or
/// `Resource`: "if either of the required `Resource` or `Action` elements are
/// missing from a key policy statement, the policy statement has no effect … but the
/// `PutKeyPolicy` API request succeeds, even though the policy statement is
/// ineffective" (same doc). The policy-lockout safety check is the OTHER half of
/// judging a document and is [`authorization::permits_policy_management`]; both are
/// reached through [`judge_key_policy`], which every operation that attaches a key
/// policy calls.
///
/// This answers WHICH documents are refused and nothing about why: the refusal carries
/// no message (see [`KeyPolicyRefusal`]), so there is no sentence to word here.
pub fn is_well_formed_key_policy(policy: &str) -> bool {
    let Ok(document) = ::serde_json::from_str::<::serde_json::Value>(policy) else {
        return false;
    };
    // The shared grammar, minus the one clause a key policy is documented not to need:
    // a statement naming no `Action` is ineffective rather than malformed.
    if ::service_common::iam_policy::resource_policy_defect_of(&document)
        .is_some_and(|defect| defect != ::service_common::iam_policy::PolicyDefect::MissingAction)
    {
        return false;
    }
    // The reading of the validator every service that ATTACHES a policy document runs,
    // minus its version clause: that validator requires a document to DECLARE a `Version`,
    // while the language lets one omit it and the grammar above already refuses a document
    // declaring a version the language does not define. What is left of it is the two
    // clauses the grammar does not state — every member name is one the language defines,
    // at the document's top level and inside each statement, and every action element names
    // actions the language can read — neither of which describes a grant any policy engine
    // could enforce.
    if ::service_common::iam_policy::attached_policy_defect(policy, |_| true).is_some_and(
        |defect| defect != ::service_common::iam_policy::AttachedPolicyDefect::UndefinedVersion,
    ) {
        return false;
    }
    // The VALUES those elements declare, read against the same language in ONE pass
    // (`identity_policy_value_defect`): the policy version, the two effect words, the
    // vendor an action or a condition key is prefaced by, and whether each resource is
    // named by an ARN or by the wildcard. Every one of those is a clause of the LANGUAGE
    // rather than of an identity policy — it reads only the values a document declares and
    // requires no element of its own — which is why it reads a key policy's values too,
    // and reading them through it is what keeps this service and every other one that
    // attaches a policy from differing about what a resource or an action may be.
    if ::service_common::iam_policy::identity_policy_value_defect(policy).is_some() {
        return false;
    }
    let Some(object) = document.as_object() else {
        return false;
    };
    // An IAM JSON policy document's `Statement` is either one statement or a list
    // of them; a key policy with no statement at all grants nothing and is not a
    // document KMS stores.
    let statements: Vec<&::serde_json::Value> = match object.get("Statement") {
        Some(::serde_json::Value::Array(statements)) if !statements.is_empty() => {
            statements.iter().collect()
        }
        Some(statement @ ::serde_json::Value::Object(_)) => vec![statement],
        Some(_) | None => return false,
    };
    statements.iter().all(|statement| {
        let Some(statement) = statement.as_object() else {
            return false;
        };
        matches!(
            statement.get("Effect").and_then(::serde_json::Value::as_str),
            Some("Allow" | "Deny")
        ) && names_a_principal(statement)
            && states_readable_conditions(statement)
    })
}

/// Whether a statement holds its grant under comparisons the IAM JSON policy language can
/// perform: its `Condition` — when it carries one — is a block of clauses, and every clause
/// names one of the operators the language defines, spelled as the language spells it.
///
/// The language fixes both the set of condition operators
/// (`::service_common::iam_policy::CONDITION_OPERATORS`, each optionally written under one
/// set qualifier and with the "if exists" suffix) and the WORDS it compares a document's
/// values against, and it compares them literally — the reading that makes a statement
/// whose `Effect` is `allow` state no effect the language defines
/// (`::service_common::iam_policy::PolicyValueDefect::MiscasedEffect`). So a clause keyed
/// by a name outside that set, in any other spelling of one of them included, states a
/// comparison nothing can perform, and a `Condition` that is not a block of clauses at all
/// keys no comparison: either way the document describes a grant no policy engine could
/// enforce, which is not a document KMS stores. A clause whose comparison is not a BLOCK OF
/// KEYS either — the condition keys the operator compares, each with the values it compares
/// them against — states no comparison for the same reason.
fn states_readable_conditions(
    statement: &::serde_json::Map<String, ::serde_json::Value>,
) -> bool {
    let Some(block) = statement.get(::service_common::iam_policy::CONDITION_ELEMENT) else {
        return true;
    };
    let Some(clauses) = block.as_object() else {
        return false;
    };
    clauses
        .iter()
        .all(|(clause, compared)| names_a_comparison(clause) && compared.is_object())
}

/// Whether `clause` names a comparison the IAM JSON policy language defines: one of its
/// condition operators as the language writes it, under at most one set qualifier and
/// optionally carrying the suffix that makes the comparison hold for a key the request
/// answers for with no value.
///
/// The three spellings are the language's own
/// (`::service_common::iam_policy::CONDITION_OPERATORS`, `CONDITION_SET_QUALIFIERS` and
/// `CONDITION_IF_EXISTS_SUFFIX`) and each is compared LITERALLY, the way the language
/// compares every other value a document declares.
fn names_a_comparison(clause: &str) -> bool {
    let named = ::service_common::iam_policy::CONDITION_SET_QUALIFIERS
        .iter()
        .find_map(|qualifier| clause.strip_prefix(*qualifier))
        .unwrap_or(clause);
    let (operator, holds_without_a_value) =
        match named.strip_suffix(::service_common::iam_policy::CONDITION_IF_EXISTS_SUFFIX) {
            Some(operator) => (operator, true),
            None => (named, false),
        };
    // The existence operator already asks whether the key is present, so the two together
    // name no comparison.
    if holds_without_a_value && operator == ::service_common::iam_policy::CONDITION_NULL_OPERATOR {
        return false;
    }
    ::service_common::iam_policy::CONDITION_OPERATORS.contains(&operator)
}

/// How KMS words the refusal of a key policy that would lock the calling principal out
/// of managing the key: the safety check's own sentence, entirely FIXED text that names
/// neither the principal nor the key.
pub const POLICY_LOCKOUT_MESSAGE: &str =
    "The new key policy will not allow you to update the key policy in the future.";

/// How KMS words the refusal of a key policy that names an identity this account does not
/// hold: the criterion's own sentence, entirely FIXED text — the offending value is NOT
/// echoed, so nothing of the submitted document appears in it.
pub const INVALID_PRINCIPALS_MESSAGE: &str =
    "Policy contains a statement with one or more invalid principals.";

/// What IAM ANSWERED about the principals a submitted key policy names.
///
/// "The principals in the key policy must exist and be visible to KMS"
/// (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`), so a document
/// is resolved against this account's IAM before it is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyPrincipals {
    /// Nothing IAM answered refuses a principal the document names.
    AllResolve,
    /// IAM answered that this account holds no identity one of them names.
    OneIsAbsent,
}

/// What IAM answers about every principal the key policy document `policy` names, asked
/// before the document is judged ([`judge_key_policy`]).
///
/// WHICH values a document names is the shared reading of a policy's principal elements
/// (`::service_common::iam_policy_principals::policy_principals`), and what IAM says about
/// one is the tree's ONE resolution of a policy principal
/// (`::service_common::iam_principal::resolve_identity`), which every other emulated service
/// that writes a resource-based policy asks — so two services handed the same principal
/// cannot answer differently. IAM holds an entity under a name AND a path and reports both,
/// so an ARN naming the right name under a path IAM holds nothing under names no identity of
/// this account either.
///
/// A refusal rests on what IAM SAID, so only a value IAM answered about can be one.
/// Everything else resolves to nothing to refuse:
///
/// * the wildcard, an account by its id or its root, a service, federated or canonical-user
///   principal, and any value that is no identity ARN at all;
/// * an identity of ANOTHER account, whose IAM this emulator is not the one to ask;
/// * a role under the path AWS reserves for SERVICE-LINKED roles, which the service it
///   belongs to creates and holds rather than the account;
/// * the CALLING principal, visible to KMS by construction — it just made this call —
///   whether or not an IAM record of this account backs it;
/// * everything, when the ask does not reach IAM at all: a refusal this emulator cannot
///   ground in an answer would withhold a grant AWS permits.
///
/// The ask travels to IAM, so call it BEFORE this service's store is locked.
pub async fn resolve_key_policy_principals(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    caller: &authorization::Caller,
    policy: &str,
) -> PolicyPrincipals {
    for principal in ::service_common::iam_policy_principals::policy_principals(policy) {
        if answers_for_itself(caller, &principal) {
            continue;
        }
        // IAM holds an entity under a name and a path, so the right name under another path
        // names no identity this account holds either: both answers that are not `Resolved`
        // are the one refusal.
        if ::service_common::iam_principal::resolve_identity(ctx, region, &principal).await
            != ::service_common::iam_principal::IdentityAnswer::Resolved
        {
            return PolicyPrincipals::OneIsAbsent;
        }
    }
    PolicyPrincipals::AllResolve
}

/// Whether `principal` is a value no ask of IAM decides: the CALLING principal, or a role
/// under the path AWS reserves for service-linked roles.
fn answers_for_itself(caller: &authorization::Caller, principal: &str) -> bool {
    if caller.arn == principal || caller.principals.iter().any(|named| named == principal) {
        return true;
    }
    // A role under the path AWS reserves for SERVICE-LINKED roles is created and held by the
    // service it belongs to rather than by the account — an Auto Scaling group's own role is
    // there because the group is — so the account's own records are not what answers for it
    // and a key policy naming one is a document KMS resolves. The reserved path is IAM's own
    // (`is_service_linked_role_path`).
    ::service_common::iam_role::role_path(principal).is_some_and(
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::is_service_linked_role_path,
    )
}

/// Why KMS will not attach a key policy document a request carried. Both classes are
/// the modelled `MalformedPolicyDocumentException` ("the specified policy is not
/// syntactically or semantically correct") and differ only in the message they carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPolicyRefusal {
    /// The document is not one KMS accepts ([`is_well_formed_key_policy`]).
    ///
    /// It carries NO message. Which criterion the document failed is not disclosed —
    /// and a parser's own account of it (a position in the request's bytes) is not
    /// something KMS tells a caller. In particular it does NOT carry
    /// [`POLICY_LOCKOUT_MESSAGE`], which is about a document KMS read and understood.
    Malformed,
    /// The document would leave the calling principal no path to a subsequent
    /// `PutKeyPolicy` on the key, and the request did not ask for the safety check to be
    /// bypassed: [`POLICY_LOCKOUT_MESSAGE`].
    Lockout,
    /// The document names an identity this account does not hold
    /// ([`resolve_key_policy_principals`]): [`INVALID_PRINCIPALS_MESSAGE`].
    AbsentPrincipal,
}

impl KeyPolicyRefusal {
    /// The message this refusal carries on the wire, `None` where it carries none.
    #[must_use]
    pub fn message(self) -> Option<String> {
        match self {
            Self::Malformed => None,
            Self::Lockout => Some(POLICY_LOCKOUT_MESSAGE.to_string()),
            Self::AbsentPrincipal => Some(INVALID_PRINCIPALS_MESSAGE.to_string()),
        }
    }
}

/// Whether `policy` is a document this request may attach to the key `key_arn`, judged
/// for the principal that made the request.
///
/// Two criteria, in the order KMS states them on the `Policy` member
/// (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`): the
/// document has to be a key policy document at all, and it "must allow the calling
/// principal to make a subsequent PutKeyPolicy request on the KMS key. This reduces the
/// risk that the KMS key becomes unmanageable. … (To omit this condition, set
/// BypassPolicyLockoutSafetyCheck to true.)" — so the second criterion is skipped for
/// exactly the request that asks for it, and is in force by default, the default the
/// member itself declares.
///
/// Nothing is written by judging, so a refused document leaves the key the policy it
/// had. One function for every operation that attaches a key policy, so `CreateKey`,
/// `PutKeyPolicy` and `ReplicateKey` cannot accept different documents.
///
/// The order is what each refusal MEANS: the safety check asks what a document KMS has
/// read leaves the caller able to do, so it is asked only of a document that is a key
/// policy document at all. A document KMS will not read is refused as the malformed
/// document it is, and never reported as a lockout — [`POLICY_LOCKOUT_MESSAGE`] states a
/// verdict about a document's effect, and the remedy it implies
/// (`BypassPolicyLockoutSafetyCheck`) does not make an unreadable document readable.
///
/// The THIRD criterion, that "the principals in the key policy must exist and be visible to
/// KMS", is asked last because the member states it last, after the two above: `principals`
/// is what IAM answered about them ([`resolve_key_policy_principals`], resolved before this
/// service's store was locked), so one document failing several criteria is refused by the
/// first of them the member names.
pub fn judge_key_policy(
    policy: &str,
    caller: &authorization::Caller,
    key_arn: &str,
    bypass_policy_lockout_safety_check: bool,
    principals: PolicyPrincipals,
) -> Result<(), KeyPolicyRefusal> {
    if !is_well_formed_key_policy(policy) {
        return Err(KeyPolicyRefusal::Malformed);
    }
    // The lockout check reads the document as the KEY WILL HOLD IT
    // ([`attached_key_policy`]), not as the request laid it out: the `Policy` member
    // admits whitespace between a document's tokens, and a document differing from
    // another only by that layout grants and denies exactly the same things — so the
    // path a document leaves open cannot depend on how it was written out.
    let attached = attached_key_policy(policy);
    if !bypass_policy_lockout_safety_check
        && !authorization::permits_policy_management(caller, &attached, key_arn)
    {
        return Err(KeyPolicyRefusal::Lockout);
    }
    if principals == PolicyPrincipals::OneIsAbsent {
        return Err(KeyPolicyRefusal::AbsentPrincipal);
    }
    Ok(())
}

/// Whether one policy statement names at least one principal, in either of the two
/// elements that name principals (`Principal`, and its negation `NotPrincipal`).
fn names_a_principal(statement: &::serde_json::Map<String, ::serde_json::Value>) -> bool {
    ["Principal", "NotPrincipal"]
        .iter()
        .any(|element| statement.get(*element).is_some_and(is_non_empty_principal))
}

/// Whether a `Principal` element names anybody: the element is a string (`"*"`), a
/// map from principal kind to one principal or a list of them, or a list — so it
/// names somebody exactly when some leaf is a non-empty string.
fn is_non_empty_principal(value: &::serde_json::Value) -> bool {
    match value {
        ::serde_json::Value::String(principal) => !principal.is_empty(),
        ::serde_json::Value::Array(principals) => principals.iter().any(is_non_empty_principal),
        ::serde_json::Value::Object(by_kind) => by_kind.values().any(is_non_empty_principal),
        _ => false,
    }
}

/// How a request naming a key policy other than the one KMS serves is refused.
///
/// `GetKeyPolicy` and `PutKeyPolicy` both take a `PolicyName` whose "only valid value is
/// default" (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="PolicyName")`),
/// so a name other than [`KEY_POLICY_NAME_DEFAULT`] is a value the member does not admit:
/// the request is MALFORMED rather than addressed to a resource that is missing, and KMS
/// refuses it as a validation fault with this ENTIRELY FIXED sentence — no key, no name
/// and no other value of the request appears in it. One constant for both operations, so a
/// reader and a writer cannot judge the same name differently.
pub const INVALID_POLICY_NAME: &str = "Invalid policy name";

#[cfg(test)]
mod tests {
    use super::*;

    /// A statement under test: the account's root granted every KMS action, held under
    /// `clause` — written out so the document differs from the accepted one in the clause's
    /// SPELLING alone.
    fn conditioned(clause: &str) -> String {
        let root = ::serde_json::Value::String(::engine::emulator_arn("iam", "", "root"));
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":{{\"AWS\":{root}}},\"Action\":\"kms:*\",\"Resource\":\"*\",\
             \"Condition\":{{\"{clause}\":{{\"aws:SecureTransport\":\"true\"}}}}}}]}}"
        )
    }

    /// A key policy holds its grant under comparisons the policy language defines: a clause
    /// keyed by an operator as the language spells it is a document KMS reads, and one
    /// keyed by anything else — a spelling in another case, a name the language does not
    /// define, a combination it leaves undefined — is not.
    ///
    /// The operators, their set qualifiers and the "if exists" suffix are the language's own
    /// (`::service_common::iam_policy::CONDITION_OPERATORS`,
    /// `CONDITION_SET_QUALIFIERS`, `CONDITION_IF_EXISTS_SUFFIX`), and the rows span the
    /// families its reference groups them in, including entries this service's recordings
    /// never named.
    #[test]
    fn a_condition_clause_names_a_comparison_the_language_defines() {
        // (case, the clause keying the statement's condition, whether KMS reads it)
        let cases: [(&str, &str, bool); 16] = [
            ("a string comparison", "StringEquals", true),
            ("its negation", "StringNotEquals", true),
            ("a case-folding string comparison", "StringEqualsIgnoreCase", true),
            ("a numeric comparison", "NumericLessThanEquals", true),
            ("a date comparison", "DateGreaterThan", true),
            ("the boolean comparison", "Bool", true),
            ("the binary comparison", "BinaryEquals", true),
            ("an address comparison", "NotIpAddress", true),
            ("an ARN comparison", "ArnLike", true),
            ("the existence comparison", "Null", true),
            ("a comparison over every value of a key", "ForAllValues:StringEquals", true),
            ("a comparison that holds without a value", "StringEqualsIfExists", true),
            // Spellings the language does not define.
            ("an operator written in another case", "stringequals", false),
            ("a qualifier written in another case", "forallvalues:StringEquals", false),
            ("a name the language does not define", "StringMatches", false),
            ("the one combination it leaves undefined", "NullIfExists", false),
        ];

        for (case, clause, read) in cases {
            let document = conditioned(clause);
            assert_eq!(
                is_well_formed_key_policy(&document),
                read,
                "case {case:?}: expected a document KMS reads = {read} for the clause \
                 {clause:?}, got {document}"
            );
        }
    }

    /// A `Condition` that is not a block of clauses at all keys no comparison, whatever
    /// else the statement says; a statement carrying no condition states none to read.
    #[test]
    fn a_condition_that_keys_no_clause_is_no_document() {
        let root = ::serde_json::Value::String(::engine::emulator_arn("iam", "", "root"));
        let statement = format!(
            "\"Effect\":\"Allow\",\"Principal\":{{\"AWS\":{root}}},\"Action\":\"kms:*\",\
             \"Resource\":\"*\""
        );
        // (case, the statement's `Condition` element as written, whether KMS reads it)
        let cases: [(&str, &str, bool); 5] = [
            ("no condition at all", "", true),
            ("an empty block of clauses", ",\"Condition\":{}", true),
            ("a condition written as a string", ",\"Condition\":\"StringEquals\"", false),
            ("a condition written as a list", ",\"Condition\":[]", false),
            ("a condition written as null", ",\"Condition\":null", false),
        ];

        for (case, condition, read) in cases {
            let document = format!("{{\"Statement\":[{{{statement}{condition}}}]}}");
            assert_eq!(
                is_well_formed_key_policy(&document),
                read,
                "case {case:?}: expected a document KMS reads = {read}, got {document}"
            );
        }
    }
}
