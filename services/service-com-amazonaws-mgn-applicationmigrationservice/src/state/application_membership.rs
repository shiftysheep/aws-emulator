// SPDX-License-Identifier: CC0-1.0

//! The SOURCE-SERVER MEMBERSHIP concern of this service's state: which application each
//! source server belongs to, which `AssociateSourceServers` records and
//! `DisassociateSourceServers` clears.
//!
//! Membership is recorded on BOTH records — the server's own `applicationID` and the
//! application's set of them — so the `totalSourceServers` an application reports and the
//! `applicationID` a source server reports cannot disagree, and every reader of either
//! sees what a membership change wrote. It is the application half of the rule
//! [`super::waves`] keeps for waves: a single-valued membership resolved whole before
//! anything is written.

use super::*;

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Record every source server the request names as belonging to the application it
    /// names, answering how many memberships that CHANGED.
    ///
    /// A source server belongs to ONE application (see [`SourceServer::application_id`]),
    /// so one already in ANOTHER application conflicts with the request
    /// ([`source_server_already_in_another_application`]) rather than moving, and one
    /// already in THIS application is left exactly as it is — which is what makes the
    /// `@idempotent` repeat of a request change nothing. `at` is the instant an application
    /// whose membership did change records as its `lastModifiedDateTime`.
    pub fn associate_source_servers_with_application(
        &mut self,
        account_id: &str,
        application_id: &str,
        source_server_ids: &[String],
        at: &str,
    ) -> Result<usize, ApplicationMembershipRefusal> {
        let targets = self.source_server_membership_targets(
            account_id,
            application_id,
            source_server_ids,
            ApplicationMembershipChange::Join,
        )?;
        Ok(self.set_source_server_membership(account_id, &targets, Some(application_id), at))
    }

    /// Take every source server the request names out of the application, answering how
    /// many memberships that CHANGED.
    ///
    /// Only a source server this application actually holds can leave it: one in ANOTHER
    /// application, and one in no application at all, is not a membership there is anything
    /// to clear, so the request conflicts with the server's current state
    /// ([`source_server_not_in_application`]) instead of answering a success for a
    /// membership that never existed.
    pub fn disassociate_source_servers_from_application(
        &mut self,
        account_id: &str,
        application_id: &str,
        source_server_ids: &[String],
        at: &str,
    ) -> Result<usize, ApplicationMembershipRefusal> {
        let targets = self.source_server_membership_targets(
            account_id,
            application_id,
            source_server_ids,
            ApplicationMembershipChange::Leave,
        )?;
        Ok(self.set_source_server_membership(account_id, &targets, None, at))
    }

    /// The source servers a membership change may touch: every one the request named,
    /// resolved in `account_id` and deduplicated, with the application resolved first.
    ///
    /// Nothing is written from here, so a request naming one id the account holds no record
    /// of is refused with NOTHING changed rather than half applied. The questions are asked
    /// in passes over the WHOLE list, so what a request is told about does not depend on
    /// which id came first: the application must be a record this account holds
    /// (`ResourceNotFoundException`) and not be ARCHIVED — an archived application is not
    /// modifiable, the rule `UpdateApplication` refuses an edit by — then every source
    /// server must name a record this account holds, and then each of them must already be
    /// in the membership the change needs, as
    /// [`ApplicationMembershipChange::refusal_for`] states it for each direction.
    fn source_server_membership_targets(
        &self,
        account_id: &str,
        application_id: &str,
        source_server_ids: &[String],
        change: ApplicationMembershipChange,
    ) -> Result<Vec<String>, ApplicationMembershipRefusal> {
        let application = self
            .application_of(account_id, application_id)
            .ok_or_else(|| {
                ApplicationMembershipRefusal::NotFound(application_not_found(application_id))
            })?;
        if application.is_archived() {
            return Err(ApplicationMembershipRefusal::Conflict(application_archived(
                application_id,
            )));
        }
        let mut targets: Vec<String> = Vec::with_capacity(source_server_ids.len());
        let mut named: Vec<&SourceServer> = Vec::with_capacity(source_server_ids.len());
        for source_server_id in source_server_ids {
            let server = self
                .source_server_of(account_id, source_server_id)
                .ok_or_else(|| {
                    ApplicationMembershipRefusal::NotFound(source_server_not_found(
                        source_server_id,
                    ))
                })?;
            // The same id twice in one list names one source server, so it is placed once.
            if !targets.iter().any(|known| known == source_server_id) {
                targets.push(source_server_id.clone());
                named.push(server);
            }
        }
        for server in &named {
            if let Some(conflict) = change.refusal_for(
                application_id,
                &server.source_server_id,
                server.application_id.as_deref(),
            ) {
                return Err(ApplicationMembershipRefusal::Conflict(conflict));
            }
        }
        Ok(targets)
    }

    /// Put every source server in `source_server_ids` into `application_id` (or, with
    /// `None`, into no application), answering how many of them that changed.
    ///
    /// The membership is written on BOTH records — the server's `applicationID` and the
    /// application's own set — so the two cannot disagree, and the application a server
    /// LEFT loses it in the same pass. Each application whose membership changed records
    /// `at` as its `lastModifiedDateTime`; a server already where this puts it is not
    /// touched at all, so neither record moves.
    ///
    /// The ids come from [`Self::source_server_membership_targets`], which resolved each of
    /// them in the account the request acts on.
    fn set_source_server_membership(
        &mut self,
        account_id: &str,
        source_server_ids: &[String],
        application_id: Option<&str>,
        at: &str,
    ) -> usize {
        let mut changed = 0usize;
        for source_server_id in source_server_ids {
            let Some(server) = self.source_server_of_mut(account_id, source_server_id) else {
                continue;
            };
            let previous = server.application_id.clone();
            if previous.as_deref() == application_id {
                continue;
            }
            server.application_id = application_id.map(str::to_string);
            if let Some(previous) = previous {
                if let Some(application) = self.application_of_mut(account_id, &previous) {
                    application.source_server_ids.remove(source_server_id);
                    application.last_modified_date_time = at.to_string();
                }
            }
            if let Some(application_id) = application_id {
                if let Some(application) = self.application_of_mut(account_id, application_id) {
                    application
                        .source_server_ids
                        .insert(source_server_id.clone());
                    application.last_modified_date_time = at.to_string();
                }
            }
            changed += 1;
        }
        changed
    }
}

/// Which direction a membership change asks for, and therefore which membership the source
/// server must already be in for the request to be servable.
///
/// A source server belongs to ONE application, so each direction has exactly one state it
/// conflicts with: joining conflicts with a membership of ANOTHER application, and leaving
/// conflicts with anything other than a membership of the application the request names.
/// The two operations share one resolution pass
/// ([`ComAmazonawsMgnApplicationmigrationserviceState::source_server_membership_targets`]),
/// so the direction is what the pass is given rather than a second pass per operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplicationMembershipChange {
    /// `AssociateSourceServers`: the source server is to belong to the application named.
    Join,
    /// `DisassociateSourceServers`: it is to stop belonging to it.
    Leave,
}

impl ApplicationMembershipChange {
    /// The modelled conflict for asking this change of a source server whose application is
    /// `held`, or `None` when the change is servable (including when it has nothing left to
    /// do, which is what makes a repeat of the request change nothing).
    fn refusal_for(
        self,
        application_id: &str,
        source_server_id: &str,
        held: Option<&str>,
    ) -> Option<ConflictException> {
        match self {
            // Already in this application: nothing to do, which is a success. In another
            // application: the single-application-per-server invariant is what the request
            // breaks.
            Self::Join => held.filter(|held| *held != application_id).map(|held| {
                source_server_already_in_another_application(source_server_id, held)
            }),
            Self::Leave if held != Some(application_id) => Some(source_server_not_in_application(
                source_server_id,
                application_id,
            )),
            Self::Leave => None,
        }
    }
}

/// The modelled refusal for associating a source server that already belongs to ANOTHER
/// application: a source server belongs to one application, so the request conflicts with
/// the membership the server already has.
///
/// The sentence names the server the request asked for and the application already holding
/// it — the same two values a caller needs to tell the conflict from a missing id, worded
/// as the wave half of this state words the pair it conflicts on
/// ([`application_not_in_wave`]). The refusal names the server in `resourceId`, since it is
/// about the server's current state.
pub fn source_server_already_in_another_application(
    source_server_id: &str,
    application_id: &str,
) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Source server {source_server_id} is already associated with application \
             {application_id}."
        )),
        code: None,
        resource_id: Some(source_server_id.to_string()),
        resource_type: Some(super::remote_source_action_jobs::SOURCE_SERVER_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The modelled refusal for disassociating a source server the named application does not
/// hold — one in another application, or one in no application at all: there is no
/// membership to clear, so the request conflicts with the server's current state rather
/// than answering a success for a membership that never existed.
pub fn source_server_not_in_application(
    source_server_id: &str,
    application_id: &str,
) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Source server {source_server_id} is not associated with application \
             {application_id}."
        )),
        code: None,
        resource_id: Some(source_server_id.to_string()),
        resource_type: Some(super::remote_source_action_jobs::SOURCE_SERVER_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// Why a change to an application's source-server membership was refused: the modelled
/// failure the operation that asked for it answers, already worded.
///
/// The two membership operations model DIFFERENT error sets, so each lifts this into its
/// own error channel; what the refusal IS — which resource was missing, which state the
/// request conflicted with — is decided once, here, for both.
#[derive(Debug)]
pub enum ApplicationMembershipRefusal {
    /// The application, or one of the source servers, is not a record this account holds:
    /// `ResourceNotFoundException` (HTTP 404).
    NotFound(ResourceNotFoundException),
    /// The request conflicts with the current state of a resource it named:
    /// `ConflictException` (HTTP 409).
    Conflict(ConflictException),
}
