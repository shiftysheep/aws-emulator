// SPDX-License-Identifier: CC0-1.0

//! The RESOURCE-BASED POLICY one function, version, alias or layer version holds: the
//! document, its statements, and the record this state keeps it as.
//!
//! `AddPermission` "grants a principal permission to use a function", `GetPolicy` "returns the
//! resource-based IAM policy for a function, version, or alias" and `RemovePermission`
//! "revokes function-use permission from an Amazon Web Services service or another Amazon Web
//! Services account" — so one record holds the whole document a resource's grants add up to,
//! and every grant is one statement of it. This module is that document: how a principal, a
//! statement and a revision are written and read, and how a statement is added to and taken
//! out of the document a read reports.
//!
//! Split out of [`super`] (the module root) so the policy document has a file of its own
//! beside the two readings it uses — [`super::policy_principal`], which decides which form a
//! principal is in, and [`super::policy_identity`] — rather than sitting among the function
//! records. Nothing here changed in the move: the items are the ones the root held, and
//! [`super`] re-exports them, so every `crate::state::…` path still resolves.

use super::*;

/// The `Principal` of a policy statement for the principal `AddPermission` was given.
///
/// The model documents the forms the member takes — "The Amazon Web Services service,
/// Amazon Web Services account, IAM user, or IAM role that invokes the function", where
/// "For Amazon Web Services services, the principal is a domain-style identifier that
/// the service defines, such as s3.amazonaws.com" — and the policy language spells each
/// of them differently:
///
/// * an account id is that account's root principal, written as its ARN;
/// * an IAM user or role is already an ARN, and is used as given;
/// * anything else is the domain-style identifier of a service principal;
/// * `*` is every principal, which the language writes as the bare string.
///
/// Which of those forms a value IS is read by [`policy_principal`], the same reading that
/// decides whether a grant may name it at all, so what is admitted and what is written
/// here cannot disagree.
#[must_use]
pub fn principal_json(principal: &str) -> String {
    if principal == EVERY_PRINCIPAL {
        return json_string(principal);
    }
    if is_account_id(principal) {
        return json_object(&[(AWS_PRINCIPAL_KEY, json_string(&root_user_arn(principal)))]);
    }
    if principal.starts_with("arn:") {
        return json_object(&[(AWS_PRINCIPAL_KEY, json_string(principal))]);
    }
    json_object(&[("Service", json_string(principal))])
}

/// The ARN of one account's ROOT USER, which is what the IAM policy language writes an account
/// id as.
///
/// The ONE spelling of it in this crate, so the principal a grant is rendered with
/// ([`principal_json`]) and the principal a supplied policy document is held in
/// ([`with_canonical_account_principals`]) cannot disagree about the form — or, if the
/// partition ever stops being the one this emulator mints every ARN in, about the partition.
#[must_use]
pub fn root_user_arn(account: &str) -> String {
    format!("arn:aws:iam::{account}:root")
}

/// One statement of a function's resource-based policy: exactly the grant one
/// `AddPermission` call described, plus the ARN it was granted on.
#[derive(Debug, Clone)]
pub struct PolicyStatement {
    /// The `StatementId`, which "differentiates the statement from others in the same
    /// policy" and is the statement's `Sid`.
    pub sid: String,
    /// The action the principal may use on the function.
    pub action: String,
    /// The principal, as supplied; [`principal_json`] renders it.
    pub principal: String,
    /// The ARN the permission is granted on: the function's unqualified ARN for a
    /// function-level statement, and the qualified one for a version or alias.
    pub resource: String,
    /// `SourceArn`, when the caller limited the grant to one invoking resource.
    pub source_arn: Option<String>,
    /// `SourceAccount`, when the caller limited the grant to one owning account.
    pub source_account: Option<String>,
    /// `PrincipalOrgID`, when the caller limited the grant to one organization.
    pub principal_org_id: Option<String>,
    /// `EventSourceToken`, when the caller required one.
    pub event_source_token: Option<String>,
    /// `FunctionUrlAuthType`, when the grant is about a function URL.
    pub function_url_auth_type: Option<String>,
    /// `InvokedViaFunctionUrl`, when the caller restricted the grant to invocations
    /// that come through a function URL.
    pub invoked_via_function_url: Option<bool>,
}

impl PolicyStatement {
    /// The `Condition` block of this statement, or `None` when the grant carries no
    /// restriction at all.
    ///
    /// Each optional member of the request restricts the grant, and each is written as
    /// the IAM condition key that expresses it. `SourceArn` is compared as an ARN — the
    /// model's note "Lambda configures the comparison using the `StringLike` operator"
    /// is why wildcards in the ARN match, which is what the ARN-typed `ArnLike` operator
    /// does — the remaining string-valued keys are compared for equality, and the
    /// boolean one with `Bool`.
    pub(super) fn condition_json(&self) -> Option<String> {
        let mut operators: Vec<(&str, String)> = Vec::new();
        if let Some(source_arn) = &self.source_arn {
            operators.push((
                "ArnLike",
                json_object(&[("AWS:SourceArn", json_string(source_arn))]),
            ));
        }

        let mut equals: Vec<(&str, String)> = Vec::new();
        if let Some(source_account) = &self.source_account {
            equals.push(("AWS:SourceAccount", json_string(source_account)));
        }
        if let Some(org_id) = &self.principal_org_id {
            equals.push(("aws:PrincipalOrgID", json_string(org_id)));
        }
        if let Some(token) = &self.event_source_token {
            equals.push(("lambda:EventSourceToken", json_string(token)));
        }
        if let Some(auth_type) = &self.function_url_auth_type {
            equals.push(("lambda:FunctionUrlAuthType", json_string(auth_type)));
        }
        if !equals.is_empty() {
            operators.push(("StringEquals", json_object(&equals)));
        }

        if let Some(via_function_url) = self.invoked_via_function_url {
            operators.push((
                "Bool",
                json_object(&[(
                    "lambda:InvokedViaFunctionUrl",
                    json_string(&via_function_url.to_string()),
                )]),
            ));
        }

        (!operators.is_empty()).then(|| json_object(&operators))
    }

    /// This statement as the JSON `AddPermission` answers with and `GetPolicy` embeds:
    /// "The permission statement that's added to the function policy".
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut members = vec![
            ("Sid", json_string(&self.sid)),
            ("Effect", json_string(STATEMENT_EFFECT_ALLOW)),
            ("Principal", principal_json(&self.principal)),
            ("Action", json_string(&self.action)),
            ("Resource", json_string(&self.resource)),
        ];
        if let Some(condition) = self.condition_json() {
            members.push(("Condition", condition));
        }
        json_object(&members)
    }
}

/// The member of a policy document that carries its statements, as the IAM policy
/// language names it.
pub(super) const POLICY_STATEMENT_MEMBER: &str = "Statement";

/// The member of a policy statement naming WHO it is about, and the key inside it that names
/// an Amazon Web Services principal, as the IAM policy language names them.
const PRINCIPAL_MEMBER: &str = "Principal";
const AWS_PRINCIPAL_KEY: &str = "AWS";

/// `document` with every `AWS` principal it names written in the one form the policy language
/// holds it in: an ACCOUNT ID alone names that account's root user, which the language writes
/// as that user's ARN.
///
/// The same reading [`principal_json`] applies to the principal an `AddPermission` grant names
/// ("an account id is that account's root principal, written as its ARN"), applied to the
/// document a caller supplies whole — so a policy reads back naming the same principal however
/// the two calls wrote it, and a reader matching the root user's ARN finds the grant an account
/// id asked for.
///
/// Every other value is left exactly as supplied: a value already an ARN names the user or role
/// it is, the wildcard names every principal, and a domain-style identifier names a service.
/// A document that is somehow not the JSON object it was accepted as is left untouched, which
/// is what keeps this from deciding anything about a value it cannot read.
#[must_use]
pub fn with_canonical_account_principals(document: &str) -> String {
    let Ok(mut parsed) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return document.to_string();
    };
    let Some(statements) = parsed.get_mut(POLICY_STATEMENT_MEMBER) else {
        return document.to_string();
    };
    // The language admits a single statement as well as a list of them, so one object is read
    // as one statement — the same rule [`PolicyRecord::with_document_statements`] reads them by.
    let mut rewritten = false;
    match statements {
        ::serde_json::Value::Array(listed) => {
            for statement in listed.iter_mut() {
                rewritten |= canonicalise_principal(statement);
            }
        }
        single => rewritten = canonicalise_principal(single),
    }
    // A document naming no account id is reported as it was supplied, down to the order its
    // members were written in: only a document this really rewrote is re-serialized.
    match rewritten {
        true => parsed.to_string(),
        false => document.to_string(),
    }
}

/// One statement's `Principal.AWS` rewritten in place, for every account id it names, and
/// whether anything was rewritten — the member carries one value or a list of them, so both are
/// walked.
fn canonicalise_principal(statement: &mut ::serde_json::Value) -> bool {
    let Some(named) = statement
        .get_mut(PRINCIPAL_MEMBER)
        .and_then(|principal| principal.get_mut(AWS_PRINCIPAL_KEY))
    else {
        return false;
    };
    match named {
        // Counted with a loop rather than with `any`, which short-circuits: every account id of
        // the list is rewritten, not only the first.
        ::serde_json::Value::Array(listed) => {
            let mut rewritten = false;
            for value in listed.iter_mut() {
                rewritten |= canonicalise_account_id(value);
            }
            rewritten
        }
        single => canonicalise_account_id(single),
    }
}

/// One principal value rewritten as the root user's ARN, where it is an account id alone, and
/// whether it was.
fn canonicalise_account_id(value: &mut ::serde_json::Value) -> bool {
    let Some(account) = value.as_str().filter(|value| is_account_id(value)) else {
        return false;
    };
    *value = ::serde_json::Value::String(root_user_arn(account));
    true
}

/// The member of a policy statement that carries its id, as the IAM policy language
/// names it; it is the `StatementId` an `AddPermission` grant was made under.
pub(super) const STATEMENT_ID_MEMBER: &str = "Sid";

/// The refusal a value that is not a policy document gets, on the operations that take one
/// as a string member.
///
/// The `Policy` member is "formatted as a JSON string", and what is wrong with a value that
/// is not one is that it does not PARSE as the policy language's document: the sentence
/// states that and nothing of the request, so it reads the same whatever was submitted.
pub const POLICY_SYNTAX_ERROR_MESSAGE: &str = "Policy has syntax errors.";

/// Whether `document` is a policy document.
///
/// The `ResourcePolicy` member is "formatted as a JSON string", and the policy language
/// writes a policy as a JSON OBJECT (a `Version` and the statements under
/// [`POLICY_STATEMENT_MEMBER`]), so a value that is not one is no policy at all.
#[must_use]
pub fn is_policy_document(document: &str) -> bool {
    ::serde_json::from_str::<::serde_json::Value>(document).is_ok_and(|parsed| parsed.is_object())
}

/// The `Sid` of the rendered policy statement `statement`, when it carries one.
pub(super) fn statement_id_of(statement: &::serde_json::Value) -> Option<&str> {
    statement
        .get(STATEMENT_ID_MEMBER)
        .and_then(::serde_json::Value::as_str)
}

/// `document` with `statement` — one rendered policy statement — appended to the
/// statements it carries, or `None` when the two cannot be merged at all.
///
/// A document this store holds was accepted as a JSON object and a statement is rendered
/// here, so both parse and the merge is always made; `None` is the answer for a value
/// that is somehow neither, which lets the caller keep the statement rather than report a
/// grant it did not store (see [`PolicyRecord::add_statement`]).
///
/// The merged document is RE-SERIALIZED, so a document that carried its members in
/// another order, or any whitespace, is reported in this one afterwards: the policy is
/// the same policy, but only a document nobody has added a statement to since is reported
/// byte for byte as it was supplied.
pub(super) fn document_with_statement(document: &str, statement: &str) -> Option<String> {
    let (Ok(mut parsed), Ok(added)) = (
        ::serde_json::from_str::<::serde_json::Value>(document),
        ::serde_json::from_str::<::serde_json::Value>(statement),
    ) else {
        return None;
    };
    let members = parsed.as_object_mut()?;
    let held = members
        .entry(POLICY_STATEMENT_MEMBER)
        .or_insert_with(|| ::serde_json::Value::Array(Vec::new()));
    match held {
        // The language admits a single statement as well as a list of them, so a
        // document carrying one becomes a document carrying both.
        ::serde_json::Value::Array(statements) => statements.push(added),
        single => {
            let first = single.take();
            *single = ::serde_json::Value::Array(vec![first, added]);
        }
    }
    Some(parsed.to_string())
}

/// `document` without the statement whose `Sid` is `sid`, or `None` when it carries no
/// statement under that id (and when the value is somehow not the JSON object a stored
/// document was accepted as).
///
/// `PutResourcePolicy` and `AddPermission` write into ONE policy document, so a statement id
/// the stored document carries is one `RemovePermission` addresses: it is taken out of the
/// document here and the rest of the document is kept. The language admits a single statement
/// as well as a list of them — the same rule [`PolicyRecord::with_document_statements`] reads
/// them by — so a document carrying the one statement being removed is left carrying none.
///
/// The remaining document is RE-SERIALIZED, exactly as a document a statement was added to is
/// ([`document_with_statement`]): the policy is the same policy, and only a document nobody
/// has changed since is reported byte for byte as it was supplied.
pub(super) fn document_without_statement(document: &str, sid: &str) -> Option<String> {
    let Ok(mut parsed) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return None;
    };
    let members = parsed.as_object_mut()?;
    let held = members.get_mut(POLICY_STATEMENT_MEMBER)?;
    match held {
        ::serde_json::Value::Array(statements) => {
            let before = statements.len();
            statements.retain(|statement| statement_id_of(statement) != Some(sid));
            if statements.len() == before {
                return None;
            }
        }
        single => {
            if statement_id_of(single) != Some(sid) {
                return None;
            }
            *single = ::serde_json::Value::Array(Vec::new());
        }
    }
    Some(parsed.to_string())
}

/// The resource-based policy of one function, version or alias: the statements
/// `AddPermission` has added to it, or the document a `PutResourcePolicy` stored, and
/// the revision they are at.
#[derive(Debug, Clone)]
pub struct PolicyRecord {
    /// The statements, in the order they were added, so the document reports them
    /// deterministically. Empty for a policy held as a whole [`PolicyRecord::document`].
    pub statements: Vec<PolicyStatement>,
    /// The whole policy document a caller supplied, in the form this service reports it.
    ///
    /// `PutResourcePolicy` "replaces any existing policy on the Lambda resource. If you
    /// previously added permissions using the AddPermission operation, the new policy
    /// overwrites those permissions", so a policy stored that way IS that document: the
    /// statements above are then empty and a later grant is merged into it (see
    /// [`PolicyRecord::add_statement`]). `None` for a policy made up of statements.
    pub document: Option<String>,
    /// The revision this policy is at. `GetPolicy` reports it, and `AddPermission`'s
    /// `RevisionId` precondition is checked against it ("For AddPermission and
    /// RemovePermission API operations: Call GetPolicy to retrieve the latest RevisionId
    /// for your resource"); a fresh one is minted on every change.
    pub revision_id: String,
}

impl Default for PolicyRecord {
    fn default() -> Self {
        Self {
            statements: Vec::new(),
            document: None,
            revision_id: mint_revision_id(),
        }
    }
}

impl PolicyRecord {
    /// The policy a caller supplied as a whole document, at a fresh revision.
    ///
    /// The document is STORED as this service reports it, which is not the caller's bytes:
    /// a resource policy is reported in the one rendering every service that attaches an
    /// IAM policy document reports it in (`service_common::iam_policy_rendering`) — the
    /// insignificant whitespace between its JSON tokens dropped, and an element the policy
    /// language types as a string or an array of them written as the string when the caller
    /// wrote a one-element array — and every `AWS` principal it names is written in the one
    /// form the policy language holds it in ([`with_canonical_account_principals`]).
    /// Everything else is the caller's: member order, the spelling of every value, and every
    /// byte inside a string literal. So the policy a caller reads back is the same text
    /// whatever layout it was submitted in, and putting back what was read stores the same
    /// bytes again.
    #[must_use]
    pub fn of_document(document: String) -> Self {
        Self {
            statements: Vec::new(),
            document: Some(::service_common::iam_policy_rendering::rendered(
                &with_canonical_account_principals(&document),
            )),
            revision_id: mint_revision_id(),
        }
    }

    /// Hand `read` the statements the STORED DOCUMENT carries, in the order it carries them,
    /// and answer what it made of them — `None` for a policy that holds no document to read
    /// them out of (one made of the statements this record holds structured, or one whose
    /// document is somehow not the JSON object it was accepted as).
    ///
    /// The policy language admits a single statement as well as a list of them, so a
    /// document carrying one object reads as one statement here: that is the one place
    /// this rule is stated, and every reader of a stored document's statements goes
    /// through it. They are LENT rather than handed over, so a reader that only counts or
    /// searches them copies none of them.
    pub(super) fn with_document_statements<T>(
        &self,
        read: impl FnOnce(&[::serde_json::Value]) -> T,
    ) -> Option<T> {
        let document = self.document.as_ref()?;
        let parsed = ::serde_json::from_str::<::serde_json::Value>(document).ok()?;
        Some(match parsed.get(POLICY_STATEMENT_MEMBER) {
            Some(::serde_json::Value::Array(statements)) => read(statements),
            Some(single) => read(::std::slice::from_ref(single)),
            None => read(&[]),
        })
    }

    /// Whether this policy already holds a statement with `sid` — among the statements
    /// `AddPermission` added, or among those the stored document carries.
    #[must_use]
    pub fn holds(&self, sid: &str) -> bool {
        if self.statements.iter().any(|statement| statement.sid == sid) {
            return true;
        }
        self.with_document_statements(|statements| {
            statements
                .iter()
                .any(|statement| statement_id_of(statement) == Some(sid))
        })
        .unwrap_or(false)
    }

    /// Add `statement` to this policy, which is what `AddPermission` appends to it.
    ///
    /// A policy held as a caller-supplied document keeps being that document, so the
    /// statement joins the statements that document carries; otherwise it joins the
    /// statements this record holds.
    ///
    /// A statement merged into a document is part of the document from then on, and
    /// `RemovePermission` takes it back out of that document by its `Sid`
    /// ([`PolicyRecord::remove_statement`]): the two writers keep ONE policy, so what one of
    /// them wrote the other addresses.
    pub fn add_statement(&mut self, statement: PolicyStatement) {
        // The document is taken out first, so a value that cannot carry the statement at
        // all (one that is somehow not the JSON object a stored document was accepted as)
        // leaves this record holding the statement structured rather than reporting a
        // grant it stored nowhere.
        match self
            .document
            .take()
            .and_then(|document| document_with_statement(&document, &statement.to_json()))
        {
            Some(merged) => self.document = Some(merged),
            None => self.statements.push(statement),
        }
    }

    /// Take the statement `sid` names out of this policy, and whether this policy held one.
    ///
    /// A statement is addressed by its `StatementId` whichever shape holds it, because
    /// `PutResourcePolicy`, `AddPermission` and `RemovePermission` are three writers of ONE
    /// policy document: the statements this record holds structured are retained over, and a
    /// statement the STORED DOCUMENT carries is taken out of that document
    /// ([`document_without_statement`]), leaving every other statement it carries where it
    /// was. `false` is the answer for a statement id this policy holds under neither, which
    /// is the one case `RemovePermission` reports as a statement it could not find.
    pub fn remove_statement(&mut self, sid: &str) -> bool {
        let before = self.statements.len();
        self.statements.retain(|statement| statement.sid != sid);
        if self.statements.len() != before {
            return true;
        }
        let Some(reduced) = self
            .document
            .as_deref()
            .and_then(|document| document_without_statement(document, sid))
        else {
            return false;
        };
        self.document = Some(reduced);
        true
    }

    /// The whole policy document, which is what `GetPolicy`'s and
    /// `GetResourcePolicy`'s `Policy` member carries.
    #[must_use]
    pub fn to_json(&self) -> String {
        if let Some(document) = &self.document {
            return document.clone();
        }
        let statements: Vec<String> = self
            .statements
            .iter()
            .map(PolicyStatement::to_json)
            .collect();
        json_object(&[
            ("Version", json_string(POLICY_LANGUAGE_VERSION)),
            ("Id", json_string(POLICY_ID)),
            (
                POLICY_STATEMENT_MEMBER,
                format!("[{}]", statements.join(",")),
            ),
        ])
    }

    /// How many statements this policy holds — those a grant added STRUCTURED and those the
    /// stored document carries, summed.
    ///
    /// The two are mutually exclusive as this record is written today
    /// ([`PolicyRecord::add_statement`] merges a grant into a stored document, and keeps
    /// statements structured only for a policy that holds no document), so the sum is one of
    /// the two in practice — and it stays right for a record that somehow holds both rather
    /// than silently dropping one side. A stored document that does not parse at all carries
    /// no statement this can count, which is the same position
    /// [`PolicyRecord::holds`] is in about it.
    #[must_use]
    pub fn statement_count(&self) -> usize {
        self.statements.len()
            + self
                .with_document_statements(<[::serde_json::Value]>::len)
                .unwrap_or(0)
    }

    /// The size of this policy as the quota accounting measures it, which is the figure a
    /// refusal over [`MAX_POLICY_SIZE_BYTES`] STATES.
    ///
    /// It is the document's own bytes plus
    /// [`POLICY_SIZE_STATEMENT_OVERHEAD_BYTES`] for every statement in it, so a policy
    /// made of many small statements measures further past the document a read returns
    /// than one made of a few large ones.
    ///
    /// What the quota is APPLIED to is a different quantity — the document this record would
    /// store ([`PolicyRecord::exceeds_the_policy_quota`]) — so the figure a refusal names is
    /// not the figure the refusal was decided by.
    #[must_use]
    pub fn measured_size(&self) -> usize {
        self.to_json().len() + POLICY_SIZE_STATEMENT_OVERHEAD_BYTES * self.statement_count()
    }

    /// How many BYTES the statements this policy holds add up to: each statement's own compact
    /// JSON, summed — the statements a grant added structured and those the stored document
    /// carries alike.
    ///
    /// This is the quantity the published quota is applied to
    /// ([`PolicyRecord::exceeds_the_policy_quota`]): what a policy holds is its statements, and
    /// the envelope a read wraps them in (the `Version` and `Id` members, the brackets and the
    /// separators between statements) is the rendering of the document rather than part of what
    /// the grants add up to.
    #[must_use]
    pub fn statements_size(&self) -> usize {
        let structured: usize = self
            .statements
            .iter()
            .map(|statement| statement.to_json().len())
            .sum();
        let stored = self
            .with_document_statements(|statements| {
                statements
                    .iter()
                    .map(|statement| statement.to_string().len())
                    .sum::<usize>()
            })
            .unwrap_or(0);
        structured + stored
    }

    /// Whether this policy is larger than the published quota admits, which is what a grant
    /// that would leave the resource holding it is refused over.
    ///
    /// The quota is applied to the STATEMENTS the policy would hold
    /// ([`PolicyRecord::statements_size`]) rather than to the figure the refusal states
    /// ([`PolicyRecord::measured_size`]) or to the whole document a read gives back: the two
    /// recordings this service has of the boundary are what say so — a grant whose statements
    /// come to more than [`MAX_POLICY_SIZE_BYTES`] is refused (corpus `simparity-wire-aws-v1`,
    /// fixture `lam-err-policy-length-exceeded`, whose five large statements are far past it),
    /// while a grant that leaves the DOCUMENT past that quota and its statements within it is
    /// SERVED (corpus `simparity-behavioral-aws-v1`, unit
    /// `lambda.add-permission-grown-policy-over-20480-characters-put-back-verbatim-rejected`,
    /// which grows a function's policy by small grants until the document a read gives back is
    /// past 20480 characters and then puts that document back). A recording of the boundary at
    /// a third shape would narrow it further, and this is the reading to revisit when one turns
    /// up.
    #[must_use]
    pub fn exceeds_the_policy_quota(&self) -> bool {
        self.statements_size() > MAX_POLICY_SIZE_BYTES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an `AWS` principal a policy document names as an ACCOUNT ID alone is held as that
    /// account's root user, which the policy language writes as that user's ARN — and every
    /// other principal is held exactly as it was supplied.
    ///
    /// The rows span what the rule generalises over: where the account id sits (the one
    /// statement of a document, one of several, one element of a list of principals), the other
    /// forms a principal takes (an ARN, the wildcard, a service), and the two documents this
    /// decides nothing about (one naming no principal at all, and one that is no policy).
    #[test]
    fn an_account_id_principal_is_held_as_that_accounts_root_user() {
        // (case, the document supplied, the principal values it must then name).
        let rows: &[(&str, ::serde_json::Value, &[&str])] = &[
            (
                "one statement naming an account id",
                ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "AWS": "000000000000" },
                        "Action": "lambda:InvokeFunction",
                    }],
                }),
                &["arn:aws:iam::000000000000:root"],
            ),
            (
                "a document whose single statement is written as one object",
                ::serde_json::json!({
                    "Statement": {
                        "Effect": "Allow",
                        "Principal": { "AWS": "210987654321" },
                        "Action": "lambda:InvokeFunction",
                    },
                }),
                &["arn:aws:iam::210987654321:root"],
            ),
            (
                "several statements, one of which names an account id",
                ::serde_json::json!({
                    "Statement": [
                        {
                            "Effect": "Allow",
                            "Principal": { "Service": "s3.amazonaws.com" },
                            "Action": "lambda:InvokeFunction",
                        },
                        {
                            "Effect": "Allow",
                            "Principal": { "AWS": "123456789012" },
                            "Action": "lambda:InvokeFunction",
                        },
                    ],
                }),
                &["s3.amazonaws.com", "arn:aws:iam::123456789012:root"],
            ),
            (
                "a list of principals, mixing an account id with an ARN",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {
                            "AWS": ["000000000000", "arn:aws:iam::000000000000:role/invoker"],
                        },
                        "Action": "lambda:InvokeFunction",
                    }],
                }),
                &[
                    "arn:aws:iam::000000000000:root",
                    "arn:aws:iam::000000000000:role/invoker",
                ],
            ),
            (
                "a principal already written as an ARN",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "AWS": "arn:aws:iam::000000000000:user/someone" },
                        "Action": "lambda:InvokeFunction",
                    }],
                }),
                &["arn:aws:iam::000000000000:user/someone"],
            ),
            (
                "the wildcard, which names every principal",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "AWS": "*" },
                        "Action": "lambda:InvokeFunction",
                    }],
                }),
                &["*"],
            ),
            (
                "a statement naming no principal at all",
                ::serde_json::json!({
                    "Statement": [{ "Effect": "Allow", "Action": "lambda:InvokeFunction" }],
                }),
                &[],
            ),
        ];
        for (case, document, expected) in rows {
            let held = with_canonical_account_principals(&document.to_string());
            let parsed: ::serde_json::Value =
                ::serde_json::from_str(&held).expect("the document still parses");
            let statements = match parsed.get(POLICY_STATEMENT_MEMBER) {
                Some(::serde_json::Value::Array(listed)) => listed.clone(),
                Some(single) => vec![single.clone()],
                None => Vec::new(),
            };
            let mut named: Vec<String> = Vec::new();
            for statement in &statements {
                let Some(principal) = statement.get(PRINCIPAL_MEMBER) else {
                    continue;
                };
                for key in [AWS_PRINCIPAL_KEY, "Service"] {
                    match principal.get(key) {
                        Some(::serde_json::Value::Array(listed)) => named.extend(
                            listed
                                .iter()
                                .filter_map(::serde_json::Value::as_str)
                                .map(str::to_string),
                        ),
                        Some(::serde_json::Value::String(single)) => named.push(single.clone()),
                        _ => {}
                    }
                }
            }
            assert_eq!(
                named, *expected,
                "case {case:?}: expected the policy to name {expected:?}, got {named:?} in {held}"
            );
        }
        // A value that is no policy document at all is left exactly as it came: nothing can be
        // read off it to rewrite.
        let not_a_policy = "not a policy";
        let held = with_canonical_account_principals(not_a_policy);
        assert_eq!(
            held, not_a_policy,
            "case \"a value that is no policy document\": expected it to be left as supplied, \
             got {held:?}"
        );
    }

    /// One grant, as `AddPermission` writes it: the statement id it is made under, on a
    /// function of this account.
    fn grant(sid: &str) -> PolicyStatement {
        PolicyStatement {
            sid: sid.to_string(),
            action: "lambda:InvokeFunction".to_string(),
            principal: "s3.amazonaws.com".to_string(),
            resource: "arn:aws:lambda:us-east-1:000000000000:function:orders".to_string(),
            source_arn: None,
            source_account: None,
            principal_org_id: None,
            event_source_token: None,
            function_url_auth_type: None,
            invoked_via_function_url: None,
        }
    }

    /// The statement ids `policy` reports, in the order a read gives them back.
    fn held_ids(policy: &PolicyRecord) -> Vec<String> {
        let parsed = ::serde_json::from_str::<::serde_json::Value>(&policy.to_json())
            .expect("a stored policy is a JSON document");
        let statements = match parsed.get(POLICY_STATEMENT_MEMBER) {
            Some(::serde_json::Value::Array(listed)) => listed.clone(),
            Some(single) => vec![single.clone()],
            None => Vec::new(),
        };
        statements
            .iter()
            .filter_map(|statement| statement_id_of(statement).map(str::to_string))
            .collect()
    }

    /// RULE: a statement is addressed by its `Sid` whichever shape of the policy holds it — the
    /// statements a grant added structured, and those a stored document carries — and every
    /// other statement is left where it was.
    ///
    /// The rows span what the rule generalises over: which shape holds the statements (grants
    /// added structured, a stored document's statement LIST, a stored document carrying ONE
    /// statement object), where the removed statement sits in them, and a statement id the
    /// policy holds under neither shape.
    #[test]
    fn a_statement_is_removed_from_whichever_shape_of_the_policy_holds_it() {
        let statement = |sid: &str| {
            ::serde_json::json!({
                "Sid": sid,
                "Effect": "Allow",
                "Principal": { "Service": "s3.amazonaws.com" },
                "Action": "lambda:InvokeFunction",
            })
        };
        // (case, the policy, the statement id removed, whether it held one, the ids it keeps)
        let rows: Vec<(&str, PolicyRecord, &str, bool, Vec<&str>)> = vec![
            (
                "grants added structured, the first of them removed",
                {
                    let mut policy = PolicyRecord::default();
                    policy.add_statement(grant("first"));
                    policy.add_statement(grant("second"));
                    policy
                },
                "first",
                true,
                vec!["second"],
            ),
            (
                "grants added structured, an id neither of them carries",
                {
                    let mut policy = PolicyRecord::default();
                    policy.add_statement(grant("first"));
                    policy.add_statement(grant("second"));
                    policy
                },
                "third",
                false,
                vec!["first", "second"],
            ),
            (
                "a stored document's statement list, the middle one removed",
                PolicyRecord::of_document(
                    ::serde_json::json!({
                        "Version": POLICY_LANGUAGE_VERSION,
                        "Statement": [
                            statement("first"),
                            statement("second"),
                            statement("third"),
                        ],
                    })
                    .to_string(),
                ),
                "second",
                true,
                vec!["first", "third"],
            ),
            (
                "a stored document's statement list, an id it does not carry",
                PolicyRecord::of_document(
                    ::serde_json::json!({
                        "Version": POLICY_LANGUAGE_VERSION,
                        "Statement": [statement("first")],
                    })
                    .to_string(),
                ),
                "second",
                false,
                vec!["first"],
            ),
            (
                "a stored document carrying ONE statement object",
                PolicyRecord::of_document(
                    ::serde_json::json!({
                        "Version": POLICY_LANGUAGE_VERSION,
                        "Statement": statement("lone"),
                    })
                    .to_string(),
                ),
                "lone",
                true,
                Vec::new(),
            ),
            (
                "a grant added on top of a stored document",
                {
                    let mut policy = PolicyRecord::of_document(
                        ::serde_json::json!({
                            "Version": POLICY_LANGUAGE_VERSION,
                            "Statement": [statement("stored")],
                        })
                        .to_string(),
                    );
                    policy.add_statement(grant("added"));
                    policy
                },
                "added",
                true,
                vec!["stored"],
            ),
        ];

        for (case, mut policy, removed, held, kept) in rows {
            let answered = policy.remove_statement(removed);
            assert_eq!(
                answered, held,
                "case {case:?}: expected the removal of {removed:?} to report held={held}, got \
                 {answered}"
            );
            let ids = held_ids(&policy);
            assert_eq!(
                ids,
                kept.iter().map(|id| (*id).to_string()).collect::<Vec<String>>(),
                "case {case:?}: expected the statements {kept:?} to be kept, got {ids:?}"
            );
            assert_eq!(
                policy.statement_count(),
                kept.len(),
                "case {case:?}: expected {} statements to be counted, got {}",
                kept.len(),
                policy.statement_count()
            );
        }
    }

    /// RULE: the published quota bounds the STATEMENTS a policy holds — their own compact JSON,
    /// summed — and not the document a read wraps them in, so a policy whose statements fit
    /// inside the quota is admitted even where that document is past it, and the figure a
    /// refusal states is the accounting's own measure of the document rather than the quantity
    /// the quota was applied to.
    #[test]
    fn the_quota_bounds_the_statements_a_policy_holds() {
        let mut policy = PolicyRecord::default();
        let one = grant("stmt-0000").to_json().len();
        // Enough grants to fill the quota's worth of statements, and not one more: every grant
        // renders to the same number of bytes, the ids being of one width.
        let fitting = MAX_POLICY_SIZE_BYTES / one;
        for index in 0..fitting {
            policy.add_statement(grant(&format!("stmt-{index:04}")));
        }
        assert!(
            !policy.exceeds_the_policy_quota(),
            "case \"the most statements the quota admits\": expected {} statement bytes to be \
             admitted, got a refusal",
            policy.statements_size()
        );
        assert_eq!(
            policy.statements_size(),
            one * fitting,
            "case \"the most statements the quota admits\": expected the statements' own bytes \
             to be measured"
        );
        // The document wraps them in an envelope and a separator between each pair, so it is
        // past the quota while the statements it carries are not — which is exactly the policy
        // this rule admits and a document-sized reading would refuse.
        assert!(
            policy.to_json().len() > policy.statements_size(),
            "case \"the most statements the quota admits\": expected the document to be longer \
             than the statements it carries"
        );
        // The figure a refusal states counts a cost beyond that document, so it is never the
        // quantity the quota is applied to.
        assert_eq!(
            policy.measured_size(),
            policy.to_json().len() + POLICY_SIZE_STATEMENT_OVERHEAD_BYTES * fitting,
            "case \"the most statements the quota admits\": expected the stated measure to count \
             the document and a cost per statement"
        );

        // One statement more and the statements themselves pass the quota, which is the grant
        // refused.
        policy.add_statement(grant(&format!("stmt-{fitting:04}")));
        assert!(
            policy.exceeds_the_policy_quota() && policy.statements_size() > MAX_POLICY_SIZE_BYTES,
            "case \"one statement past the quota\": expected {} statement bytes to be refused",
            policy.statements_size()
        );
    }
}
