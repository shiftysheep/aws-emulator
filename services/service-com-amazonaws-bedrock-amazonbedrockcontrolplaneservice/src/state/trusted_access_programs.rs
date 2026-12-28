// SPDX-License-Identifier: CC0-1.0

//! The TRUSTED ACCESS PROGRAM family: the programs this emulator's Amazon Bedrock
//! publishes, the enrollment preference each scope of an account can store for one, and the
//! participation a read resolves out of the two.
//!
//! One file for the family because every operation that reports a program reports the SAME
//! field set — the model says so: `GetTrustedAccessProgram` "returns the same flat summary
//! as a ListTrustedAccessPrograms item"
//! (`smithy_query(query="operation",operation="GetTrustedAccessProgram")`) — so the
//! published row, the stored preference and the ONE projection of the two belong together
//! rather than in one operation's file.
//!
//! The programs themselves are PUBLISHED data rather than a resource a request creates: no
//! operation of this service adds one or takes one away, so [`TRUSTED_ACCESS_PROGRAMS`] is a
//! constant, the way the published prompt routers and cross-region inference profiles of
//! this service are. What a request CAN change is the enrollment preference stored at a
//! scope — the account's, its organization's, or a named project's — which is why those
//! records live in the store ([`super::ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::trusted_access_enrollments`])
//! and the participation a read reports is resolved over them
//! ([`super::ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::trusted_access_participation`]).

use super::*;

/// `TrustedAccessProgramOptIn` — "Defer to a broader scope without accepting or declining
/// the program at this scope" (`smithy_query(query="shape",shape="TrustedAccessProgramOptIn")`),
/// which is also the preference a scope that stored none holds.
pub const TRUSTED_ACCESS_OPT_IN_INHERIT: &str = "inherit";

/// `TrustedAccessProgramOptIn` — "Accept the program's terms and opt in at this scope".
pub const TRUSTED_ACCESS_OPT_IN_ENABLED: &str = "enabled";

/// `TrustedAccessProgramOptIn` — "Explicitly opt out at this scope".
pub const TRUSTED_ACCESS_OPT_IN_DISABLED: &str = "disabled";

/// `TrustedAccessProgramScope` — "The calling AWS account"
/// (`smithy_query(query="shape",shape="TrustedAccessProgramScope")`).
pub const TRUSTED_ACCESS_SCOPE_ACCOUNT: &str = "account";

/// `TrustedAccessProgramScope` — "The calling account's current organization".
pub const TRUSTED_ACCESS_SCOPE_ORGANIZATION: &str = "organization";

/// `TrustedAccessProgramScope` — "The named project addressed by the request".
pub const TRUSTED_ACCESS_SCOPE_PROJECT: &str = "project";

/// `TrustedAccessProgramScope` — "Program fallback when no stored record decides the status.
/// This is not a writable scope."
pub const TRUSTED_ACCESS_SCOPE_PROGRAM_DEFAULT: &str = "program_default";

/// `TrustedAccessProgramStatus` — "No applicable approval or revocation exists. The status
/// reason explains how to request access."
/// (`smithy_query(query="shape",shape="TrustedAccessProgramStatus")`).
pub const TRUSTED_ACCESS_STATUS_REQUESTABLE: &str = "requestable";

/// `TrustedAccessProgramStatus` — "Approved with no resolved enabled or disabled
/// preference".
pub const TRUSTED_ACCESS_STATUS_ELIGIBLE: &str = "eligible";

/// `TrustedAccessProgramStatus` — "Approved and opted in for the evaluated context".
pub const TRUSTED_ACCESS_STATUS_ENABLED: &str = "enabled";

/// `TrustedAccessProgramStatus` — "Approved and explicitly opted out at the deciding
/// enrollment scope".
pub const TRUSTED_ACCESS_STATUS_DISABLED: &str = "disabled";

/// One trusted access program Amazon Bedrock publishes, as every operation that reports a
/// program reports it.
///
/// Every field is `&'static` for the reason [`FoundationModel`]'s are: the programs are
/// published rather than brought into being by a request, so these rows are the same for
/// every account and no handler writes one. What is resolved PER ACCOUNT — the status, the
/// scope that decided it and the stored preference — is not here but in
/// [`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::trusted_access_participation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedAccessProgram {
    /// `programId` (`TrustedAccessProgramId`, `^[a-z0-9]+-[a-z0-9-]+$`, len 3..64) — the id
    /// every operation names the program by, and the resource half of
    /// [`trusted_access_program_arn`].
    pub program_id: &'static str,
    /// `name` (`TrustedAccessProgramName`, len 1..128) — the program's display name.
    pub name: &'static str,
    /// `description` — what the program is and what it changes about model access or data
    /// handling.
    pub description: &'static str,
    /// `providerName` (`BrandedName`, len 1..20) — the model provider offering the program.
    pub provider_name: &'static str,
    /// `detailsUrl` (`TrustedAccessProgramUrl`, `^https://[^\s]+$`) — where the program's
    /// details, terms and instructions for obtaining access are published.
    pub details_url: &'static str,
    /// `enrollmentUrl` — the provider's application intake URL, `None` for a program with no
    /// customer-facing intake, in which case the member is omitted (the model: "Omitted when
    /// the program has no customer-facing intake URL").
    pub enrollment_url: Option<&'static str>,
    /// Whether EVERY account is approved for this program without applying for it — the
    /// "automatic eligibility" the status enum names, which the program grants at the
    /// `program_default` scope.
    ///
    /// A published per-program fact, not something derivable from the row beside it: a
    /// program the provider admits accounts to one at a time publishes the same fields as one
    /// open to every account, and only the program's own terms say which it is. A program
    /// that grants no automatic eligibility is `requestable` until an approval applies to the
    /// account.
    pub automatic_eligibility: bool,
}

impl TrustedAccessProgram {
    /// The sentence a `requestable` status reports as its `statusReason`: "Nonempty
    /// explanation for requestable or revoked status"
    /// (`smithy_query(query="shape",shape="TrustedAccessProgramSummary")`).
    ///
    /// Built from the program's own published fields — who grants access and where the terms
    /// and instructions are published — so the explanation names the program the caller
    /// asked about rather than repeating one sentence for every program.
    #[must_use]
    pub fn request_access_reason(&self) -> String {
        match self.enrollment_url {
            Some(enrollment_url) => format!(
                "No approval applies to this context. Apply to {} at {enrollment_url} and see \
                 {} for the program's terms.",
                self.provider_name, self.details_url
            ),
            None => format!(
                "No approval applies to this context. See {} for {}'s terms and instructions \
                 for obtaining access.",
                self.details_url, self.provider_name
            ),
        }
    }
}

/// The trusted access programs this emulator's Amazon Bedrock publishes, in `programId`
/// order — which is the order a listing reports them in ("Visible programs, ordered by
/// program ID", `smithy_query(query="shape",shape="TrustedAccessProgramSummaries")`).
///
/// A PUBLISHED catalog, the way [`PUBLISHED_MARKETPLACE_MODELS`] is: a trusted access program
/// is offered by a model provider and no request of this service creates one, so this is the
/// set a `programIdentifier` can name — nothing a caller adds to or removes from. The rows
/// are the providers whose models this emulator's catalog already publishes
/// ([`FOUNDATION_MODELS`]), and the catalog is deliberately a SMALL one spanning the forms a
/// program takes — granted to every account or granted by application, with a customer-facing
/// intake URL or without one — because the rule, how participation resolves over a program
/// and the account's stored preferences, and not the catalog's membership is what this
/// emulator has to get right.
pub const TRUSTED_ACCESS_PROGRAMS: &[TrustedAccessProgram] = &[
    TrustedAccessProgram {
        program_id: "amazon-model-improvement",
        name: "Amazon model improvement program",
        description: "Shares a sample of the prompts and completions your account sends to \
                      Amazon's foundation models with Amazon, which uses them to improve \
                      those models. Participation changes no model's availability.",
        provider_name: "Amazon",
        details_url: "https://docs.aws.amazon.com/bedrock/latest/userguide/trusted-access-programs.html",
        enrollment_url: None,
        automatic_eligibility: true,
    },
    TrustedAccessProgram {
        program_id: "anthropic-expanded-model-access",
        name: "Anthropic expanded model access",
        description: "Grants access to Anthropic models and model capabilities that Anthropic \
                      releases to approved accounts only. Anthropic reviews each application \
                      before granting access.",
        provider_name: "Anthropic",
        details_url: "https://docs.aws.amazon.com/bedrock/latest/userguide/trusted-access-programs.html",
        enrollment_url: Some(
            "https://docs.aws.amazon.com/bedrock/latest/userguide/trusted-access-programs-apply.html",
        ),
        automatic_eligibility: false,
    },
    TrustedAccessProgram {
        program_id: "meta-research-model-access",
        name: "Meta research model access",
        description: "Grants research-only access to Meta models that have not been released \
                      for production use. Meta admits the accounts it approves and publishes \
                      no intake form.",
        provider_name: "Meta",
        details_url: "https://docs.aws.amazon.com/bedrock/latest/userguide/trusted-access-programs.html",
        enrollment_url: None,
        automatic_eligibility: false,
    },
    TrustedAccessProgram {
        program_id: "stability-ai-content-review",
        name: "Stability AI content review",
        description: "Shares the images your account generates with Stability AI models for \
                      content review by Stability AI, and reports the review's findings back \
                      to your account.",
        provider_name: "Stability AI",
        details_url: "https://docs.aws.amazon.com/bedrock/latest/userguide/trusted-access-programs.html",
        enrollment_url: Some(
            "https://docs.aws.amazon.com/bedrock/latest/userguide/trusted-access-programs-apply.html",
        ),
        automatic_eligibility: true,
    },
];

/// The most enrollment preferences one writable scope may hold at once, past which a write that
/// would add another is refused.
///
/// The emulator's own bound rather than a published quota, the way
/// [`MAX_PROJECTS_PER_ACCOUNT`] is: a preference is stored under the program the request named
/// ([`published_trusted_access_program`] decides only what is APPROVED, not what a scope may
/// hold a preference for), so without a server-side cap a caller could grow this part of the
/// store with nothing but fresh program identifiers. Generous beside the published catalog, so
/// a client holding preferences for programs this emulator publishes none of still writes every
/// one of them.
pub const MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE: usize = 100;

/// What an enrollment write past [`MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE`] is refused with.
///
/// The emulator's own sentence, like the bound it reports: the operations model no quota error,
/// so the write is refused with the class this service refuses a write it will not take with,
/// and the sentence interpolates the bound from the constant above and nothing of the request.
#[must_use]
pub fn trusted_access_enrollment_quota_message() -> String {
    format!(
        "this scope already holds the maximum of {MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE} \
         trusted access program enrollment settings"
    )
}

/// What an enrollment WRITE answers while no applicable approval reaches the scope it
/// addresses, or an applicable revocation has taken that scope's eligibility away.
///
/// Every enrollment write of the family states the rule — "Enabling requires applicable
/// project, account, or organization approval and no applicable revocation, including when
/// repeating an enabled setting; otherwise returns ConflictException and preserves the stored
/// setting" (`smithy_query(query="doc",shape="PutTrustedAccessProgramProjectEnrollment")`, and
/// the same sentence on the account write) — so the answer belongs to the family rather than to
/// one of its operations.
///
/// It reports the thing the request needs and does not have, naming the program the request
/// itself carried and the scope it addressed — the only variable parts — and nothing else of
/// it: no account id, no project ARN.
#[must_use]
pub fn trusted_access_not_approved_message(
    program_id: &str,
    scope: &TrustedAccessEnrollmentScope,
) -> String {
    format!(
        "No applicable approval for trusted access program {program_id} applies to this {}.",
        scope.reported_as()
    )
}

/// The published program a `TrustedAccessProgramIdentifier` names, in either spelling the shape
/// admits, or `None` while this Amazon Bedrock publishes no program under it.
///
/// The ONE lookup over the published catalog, so an operation that reports a program and one
/// that writes against it cannot disagree about which identifier names which row.
#[must_use]
pub fn published_trusted_access_program(
    identifier: &str,
) -> Option<&'static TrustedAccessProgram> {
    let program_id = trusted_access_program_id(identifier);
    TRUSTED_ACCESS_PROGRAMS
        .iter()
        .find(|program| program.program_id == program_id)
}

/// The ARN that names the published program `program_id`:
/// `arn:<partition>:bedrock::aws:trusted-access-program/<id>`, as
/// `TrustedAccessProgramIdentifier` spells it — "a trusted access program ID or its
/// system-owned global ARN, arn:<partition>:bedrock::aws:trusted-access-program/<id>"
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`).
///
/// The programs are AWS's OWN rather than an account's resources, so the ARN carries no region
/// and the account field `aws` — which is why it is spelled here rather than minted through
/// the account-and-region ARN builder every resource of this account is named by. The
/// PARTITION is still this endpoint's own ([`served_partition`]) rather than a literal, as the
/// member's own form (`arn:aws(-[^:]+)?:…`) leaves it to the endpoint; a reading that cannot
/// place it leaves the ARN grammar's empty field, which names no partition rather than another
/// endpoint's.
#[must_use]
pub fn trusted_access_program_arn(program_id: &str) -> String {
    format!(
        "arn:{}:{ARN_NAMESPACE}::aws:{TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE}/{program_id}",
        served_partition().unwrap_or_default()
    )
}

/// The `programId` a `TrustedAccessProgramIdentifier` names, in either spelling the shape
/// admits — the program's own id, and the system-owned global ARN that names it
/// ([`trusted_access_program_arn`]).
///
/// The canonical spelling, so both spellings of one identifier reach the same stored
/// enrollment row rather than two. Stated once here because every operation that addresses a
/// program reads the same member the same way, so two spellings of the reading could disagree
/// about which program a caller named.
#[must_use]
pub fn trusted_access_program_id(identifier: &str) -> &str {
    // The ARN spelling names the program in its resource field; the bare spelling is the id
    // itself, which no ARN parse reads.
    ::service_common::arn::resource_id_of_type(identifier, TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE)
        .unwrap_or(identifier)
}

/// Whether `identifier` is a trusted access program ARN of a PARTITION this endpoint does not
/// serve.
///
/// `TrustedAccessProgramIdentifier` states the rule — "An ARN must use this request's AWS
/// partition" (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`) — and
/// such an ARN is one this service could not read as the identifier of a program of this
/// endpoint rather than a program to look up, which is a different answer to a caller from a
/// program this Amazon Bedrock does not publish: the first reports a request to fix, the
/// second a program that is not there.
///
/// The reading itself is this service's ONE reading of an ARN's partition
/// ([`arn_of_type_names_another_partition`]), applied to the resource type this member names,
/// so it cannot disagree with the reading the request seam applies to the resource types the
/// corpus records this service reading ahead of every handler.
#[must_use]
pub fn trusted_access_program_arn_names_another_partition(identifier: &str) -> bool {
    arn_of_type_names_another_partition(identifier, TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE)
}

/// The SCOPE an enrollment preference is stored at: the scopes
/// `TrustedAccessProgramScope` names as writable — the calling account, its current
/// organization and a named project — which are the scopes
/// `Put…AccountEnrollment`, `Put…OrganizationEnrollment` and `Put…ProjectEnrollment` write.
///
/// `program_default` is NOT a variant: the model documents it as "Program fallback when no
/// stored record decides the status. This is not a writable scope", so it is what a
/// resolution reports when no enrollment decided, never a key something is stored under.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrustedAccessEnrollmentScope {
    /// The calling account's current organization — the broadest scope.
    Organization,
    /// The calling account.
    Account,
    /// One named project of the calling account, by its `ProjectArn` — the canonical
    /// spelling, so both spellings of a `ProjectIdentifier` reach one record.
    Project(String),
}

impl TrustedAccessEnrollmentScope {
    /// The `TrustedAccessProgramScope` value this scope is reported as.
    #[must_use]
    pub fn reported_as(&self) -> &'static str {
        match self {
            Self::Organization => TRUSTED_ACCESS_SCOPE_ORGANIZATION,
            Self::Account => TRUSTED_ACCESS_SCOPE_ACCOUNT,
            Self::Project(_) => TRUSTED_ACCESS_SCOPE_PROJECT,
        }
    }
}

/// One stored enrollment preference: the `TrustedAccessProgramOptIn` a scope last stored for
/// a program, and when that stored preference last CHANGED.
///
/// `updated_at` moves only when the preference does — the model: "Changing the preference
/// records a new updatedAt. Repeating the same stored preference preserves updatedAt"
/// (`smithy_query(query="operation",operation="PutTrustedAccessProgramAccountEnrollment")`)
/// — so it is written by the enrollment write that changed the value and read by every
/// resolution that resolves to it.
#[derive(Debug, Clone)]
pub struct TrustedAccessEnrollment {
    /// `optIn` — the preference stored at this scope, one of
    /// [`TRUSTED_ACCESS_OPT_IN_INHERIT`], [`TRUSTED_ACCESS_OPT_IN_ENABLED`] and
    /// [`TRUSTED_ACCESS_OPT_IN_DISABLED`]. A `String` rather than a `&'static str` because a
    /// request chooses it.
    pub opt_in: String,
    /// When the stored preference last changed.
    pub updated_at: SystemTime,
}

impl ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState {
    /// The enrollment preference stored at `scope` for `program_id`, or `None` while that
    /// scope has stored none.
    #[must_use]
    pub fn trusted_access_enrollment(
        &self,
        scope: &TrustedAccessEnrollmentScope,
        program_id: &str,
    ) -> Option<&TrustedAccessEnrollment> {
        self.trusted_access_enrollments
            .get(&(scope.clone(), program_id.to_string()))
    }

    /// Whether `scope` has ROOM to hold a preference for `program_id`: either it already holds
    /// one for that program, which a write REPLACES, or it holds fewer than
    /// [`MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE`].
    ///
    /// The bound every enrollment write asks about before it adds a row, so this part of the
    /// store cannot grow past the live resources the quotas admit however many program
    /// identifiers a caller sends.
    #[must_use]
    pub fn trusted_access_enrollment_has_room(
        &self,
        scope: &TrustedAccessEnrollmentScope,
        program_id: &str,
    ) -> bool {
        self.trusted_access_enrollment(scope, program_id).is_some()
            || self
                .trusted_access_enrollments
                .keys()
                .filter(|(held, _)| held == scope)
                .count()
                < MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE
    }

    /// Store `opt_in` as the preference `scope` holds for `program_id`, and hand back the row
    /// now stored — so a write reports exactly what the next read of that scope reports.
    ///
    /// "Changing the preference records a new updatedAt. Repeating the same stored preference
    /// preserves updatedAt"
    /// (`smithy_query(query="operation",operation="PutTrustedAccessProgramProjectEnrollment")`),
    /// so the instant moves only where the VALUE does: a scope that holds no row gets one dated
    /// by this write, a write that changes the preference re-dates the row, and a write
    /// repeating what the row already holds leaves its instant where it was.
    ///
    /// The slot is reached through the entry API, so the row is keyed exactly as every read of
    /// it is ([`Self::trusted_access_enrollment`]) and a further write REPLACES the one entry
    /// that `(scope, programId)` pair holds rather than adding a second.
    pub fn store_trusted_access_enrollment(
        &mut self,
        scope: &TrustedAccessEnrollmentScope,
        program_id: &str,
        opt_in: &str,
        now: SystemTime,
    ) -> &TrustedAccessEnrollment {
        let stored = self
            .trusted_access_enrollments
            .entry((scope.clone(), program_id.to_string()))
            .or_insert_with(|| TrustedAccessEnrollment {
                opt_in: opt_in.to_string(),
                updated_at: now,
            });
        if stored.opt_in != opt_in {
            stored.opt_in = opt_in.to_string();
            stored.updated_at = now;
        }
        stored
    }

    /// Whether an applicable approval, and no applicable revocation, leaves `scope` able to opt
    /// IN to the program `program_identifier` names — what every enrollment write requires of a
    /// request storing `enabled`, "including when repeating an enabled setting".
    ///
    /// An approval is the PROVIDER's to grant, and what this Amazon Bedrock publishes about a
    /// program is the whole of what it knows about one ([`TRUSTED_ACCESS_PROGRAMS`]) — so an
    /// identifier it publishes no program under is one no approval applies to, which is the
    /// state `TrustedAccessProgramStatus` calls `requestable`. A published program is read off
    /// the ONE projection every report of a program is resolved through
    /// ([`Self::trusted_access_participation`]) rather than a second reading of the same facts,
    /// so what a write accepts cannot disagree with the eligibility a read then reports:
    /// `requestable` is "no applicable approval or revocation exists" and `revoked` is "an
    /// applicable revocation removes eligibility"
    /// (`smithy_query(query="shape",shape="TrustedAccessProgramStatus")`), while every other
    /// status that resolution reports is one an approval reached.
    #[must_use]
    pub fn trusted_access_enabling_is_approved(
        &self,
        program_identifier: &str,
        scope: &TrustedAccessEnrollmentScope,
    ) -> bool {
        let Some(program) = published_trusted_access_program(program_identifier) else {
            return false;
        };
        let project_arn = match scope {
            TrustedAccessEnrollmentScope::Project(arn) => Some(arn.as_str()),
            TrustedAccessEnrollmentScope::Account | TrustedAccessEnrollmentScope::Organization => {
                None
            }
        };
        matches!(
            self.trusted_access_participation(program, project_arn)
                .status
                .as_str(),
            TRUSTED_ACCESS_STATUS_ELIGIBLE
                | TRUSTED_ACCESS_STATUS_ENABLED
                | TRUSTED_ACCESS_STATUS_DISABLED
        )
    }

    /// `program`'s participation resolved for this account and, when the request named one,
    /// for `project_arn` — the one projection every operation that reports a program reports
    /// it through, so a listed summary and a read of that one program cannot disagree about a
    /// member.
    ///
    /// The resolution:
    ///
    /// * the resolved `optIn` is the preference of the MOST SPECIFIC scope that decided one —
    ///   the named project, then the account, then its organization — and `inherit` when none
    ///   did, since a scope storing `inherit` defers to a broader one, as does a scope holding
    ///   a value outside `TrustedAccessProgramOptIn`; `updatedAt` is that enrollment's own
    ///   instant, and is omitted for `inherit` because no stored preference supplied it;
    /// * `eligibilityScope` is the scope supplying the applicable approval, which for a
    ///   program open to every account is `program_default`, and is omitted for a program no
    ///   approval applies to;
    /// * the `status` follows from the two: a program with an applicable approval is `enabled`
    ///   or `disabled` when a preference decided one and `eligible` while none did, and a
    ///   program with no applicable approval is `requestable` with the explanation its own row
    ///   publishes — whatever preference is stored, which the model preserves "independently
    ///   of eligibility";
    /// * `source` is the scope that DECIDED the status: the enrollment's scope where a stored
    ///   preference decided it, and `program_default` where the program's own terms did.
    #[must_use]
    pub fn trusted_access_participation(
        &self,
        program: &TrustedAccessProgram,
        project_arn: Option<&str>,
    ) -> TrustedAccessProgramSummary {
        // Most specific scope first: a project enrollment outranks the account's, which
        // outranks the organization's.
        let mut scopes = Vec::with_capacity(3);
        if let Some(project_arn) = project_arn {
            scopes.push(TrustedAccessEnrollmentScope::Project(
                project_arn.to_string(),
            ));
        }
        scopes.push(TrustedAccessEnrollmentScope::Account);
        scopes.push(TrustedAccessEnrollmentScope::Organization);

        // A scope DECIDES only by storing one of the two preferences that accept or decline
        // the program: `inherit` defers to a broader scope by definition, and a value outside
        // `TrustedAccessProgramOptIn` is no preference this service can resolve, so it defers
        // too rather than deciding a status out of a value the enum does not publish.
        let deciding = scopes.iter().find_map(|scope| {
            let enrollment = self.trusted_access_enrollment(scope, program.program_id)?;
            matches!(
                enrollment.opt_in.as_str(),
                TRUSTED_ACCESS_OPT_IN_ENABLED | TRUSTED_ACCESS_OPT_IN_DISABLED
            )
            .then_some((scope, enrollment))
        });
        let opt_in = deciding.map_or_else(
            || TRUSTED_ACCESS_OPT_IN_INHERIT.to_string(),
            |(_, enrollment)| enrollment.opt_in.clone(),
        );
        let updated_at = deciding.map(|(_, enrollment)| date_time(enrollment.updated_at));

        let (status, source, eligibility_scope, status_reason) = if program.automatic_eligibility {
            // Every value `opt_in` can hold here is one of the two deciding preferences or
            // `inherit`, which is what the scope search above leaves.
            let status = match opt_in.as_str() {
                TRUSTED_ACCESS_OPT_IN_ENABLED => TRUSTED_ACCESS_STATUS_ENABLED,
                TRUSTED_ACCESS_OPT_IN_DISABLED => TRUSTED_ACCESS_STATUS_DISABLED,
                _ => TRUSTED_ACCESS_STATUS_ELIGIBLE,
            };
            (
                status,
                deciding.map_or(TRUSTED_ACCESS_SCOPE_PROGRAM_DEFAULT, |(scope, _)| {
                    scope.reported_as()
                }),
                Some(TRUSTED_ACCESS_SCOPE_PROGRAM_DEFAULT.to_string()),
                None,
            )
        } else {
            (
                TRUSTED_ACCESS_STATUS_REQUESTABLE,
                TRUSTED_ACCESS_SCOPE_PROGRAM_DEFAULT,
                None,
                Some(program.request_access_reason()),
            )
        };

        TrustedAccessProgramSummary {
            program_id: program.program_id.to_string(),
            name: program.name.to_string(),
            description: program.description.to_string(),
            provider_name: program.provider_name.to_string(),
            details_url: program.details_url.to_string(),
            enrollment_url: program.enrollment_url.map(ToString::to_string),
            status: status.to_string(),
            status_reason,
            source: source.to_string(),
            eligibility_scope,
            resolved_for: TrustedAccessResolutionContext {
                account_id: ::engine::emulator_account_id().to_string(),
                project_arn: project_arn.map(ToString::to_string),
            },
            opt_in,
            updated_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every published row satisfies the constraints the model declares for the members it
    /// fills, so no catalog entry can be reported through a member it would break.
    #[test]
    fn every_published_program_fills_its_members_within_their_declared_form() {
        for program in TRUSTED_ACCESS_PROGRAMS {
            let id = program.program_id;
            assert!(
                (3..=64).contains(&id.len()),
                "case {id:?}: TrustedAccessProgramId is @length(3..64), got {}",
                id.len()
            );
            // `^[a-z0-9]+-[a-z0-9-]+$`: a lowercase alphanumeric run, then a hyphen, then a
            // run that may itself carry hyphens.
            let (head, tail) = id.split_once('-').unwrap_or((id, ""));
            assert!(
                !head.is_empty()
                    && head
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()),
                "case {id:?}: the id's first segment must be [a-z0-9]+, got {head:?}"
            );
            assert!(
                !tail.is_empty()
                    && tail
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
                "case {id:?}: the id's remainder must be [a-z0-9-]+, got {tail:?}"
            );
            assert!(
                (1..=128).contains(&program.name.len()),
                "case {id:?}: TrustedAccessProgramName is @length(1..128), got {}",
                program.name.len()
            );
            assert!(
                (1..=20).contains(&program.provider_name.len()),
                "case {id:?}: BrandedName is @length(1..20), got {}",
                program.provider_name.len()
            );
            for (member, url) in [
                ("detailsUrl", Some(program.details_url)),
                ("enrollmentUrl", program.enrollment_url),
            ] {
                let Some(url) = url else { continue };
                assert!(
                    url.starts_with("https://") && !url.contains(char::is_whitespace),
                    "case {id:?}: TrustedAccessProgramUrl is ^https://[^\\s]+$, got {member} \
                     {url:?}"
                );
            }
            assert!(
                !program.description.is_empty(),
                "case {id:?}: description is @required and nonempty"
            );
            assert!(
                !program.request_access_reason().is_empty(),
                "case {id:?}: a requestable statusReason is nonempty"
            );
        }
    }

    /// RULE: a `TrustedAccessProgramIdentifier` names the program its resource field carries
    /// in either spelling the shape admits, and an ARN of a partition this endpoint does not
    /// serve is one this service could not read as a program of this endpoint ("An ARN must
    /// use this request's AWS partition").
    #[test]
    fn a_program_identifier_is_read_in_either_spelling_and_only_in_this_partition() {
        let published = TRUSTED_ACCESS_PROGRAMS
            .first()
            .expect("the catalog publishes at least one program")
            .program_id;
        let other_partition = format!(
            "arn:aws-us-gov:{ARN_NAMESPACE}::aws:{TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE}/{published}"
        );
        // A project ARN: another member's business, so the program reading leaves it alone.
        let project = project_arn("us-west-2", "proj_aaaaaaaaaaaaaaaaaaaa");
        // (case, identifier, the programId it names, whether it names another partition)
        let rows: Vec<(&str, String, &str, bool)> = vec![
            ("the bare program id", published.to_string(), published, false),
            (
                "the program's global ARN",
                trusted_access_program_arn(published),
                published,
                false,
            ),
            (
                "an id this catalog publishes no program under",
                "zzz-unpublished-program".to_string(),
                "zzz-unpublished-program",
                false,
            ),
            (
                "the same program's ARN in another partition",
                other_partition,
                published,
                // Read as the program it names — and refused for its partition, which is the
                // next assertion.
                true,
            ),
            (
                "an ARN of another resource type",
                project.clone(),
                project.as_str(),
                false,
            ),
        ];
        for (case, identifier, program_id, another_partition) in &rows {
            assert_eq!(
                trusted_access_program_id(identifier),
                *program_id,
                "case {case}: expected the identifier to name {program_id:?}"
            );
            assert_eq!(
                trusted_access_program_arn_names_another_partition(identifier),
                *another_partition,
                "case {case}: expected another_partition={another_partition}, got the opposite \
                 for {identifier:?}"
            );
        }
    }

    /// Every published program is published ONCE and the catalog is in the `programId` order
    /// a listing reports it in, so the order a response carries is the catalog's own.
    #[test]
    fn the_catalog_is_in_program_id_order_with_no_id_published_twice() {
        let ids: Vec<&str> = TRUSTED_ACCESS_PROGRAMS
            .iter()
            .map(|program| program.program_id)
            .collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(
            ids, sorted,
            "case the published catalog: expected programId order {sorted:?}, got {ids:?}"
        );
        let distinct: ::std::collections::BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case the published catalog: every programId is published once, got {ids:?}"
        );
    }
}
