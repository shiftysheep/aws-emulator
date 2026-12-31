// SPDX-License-Identifier: CC0-1.0

//! What a CLIENT SERVICE starting to use an application puts in place, and takes down again
//! when it stops.
//!
//! # The rule this module implements
//!
//! An application association is an application being USED by a client service on the customer's
//! behalf: the application itself only describes the external endpoint, and nothing is
//! associated with it until a client associates it. AppIntegrations publishes no create for an
//! `ApplicationAssociation` (`smithy_query(query="digest")` binds a create for every other
//! resource of this service and none for this one) — the association comes into being on the
//! side of the client that associates the application — so this module is the seam that client
//! reaches, and the two observable things such an association is are both put in place here:
//!
//! * this service holds ONE `ApplicationAssociation` for it, which `ListApplicationAssociations`
//!   reports with the associating client's own id ([`ApplicationAssociationSummary$ClientId`]);
//! * `DeleteApplication` refuses to let the application be deleted under it
//!   ([`super::application_still_associated`]), until the client disassociates or the delete
//!   forces it.
//!
//! Disassociating takes the record back out again, and the application is deletable afterwards.
//!
//! # Resolving the application first
//!
//! A client associates an application by its ARN, and this service is the one that knows whether
//! it holds one: [`associate_application`] therefore resolves the identifier the way every
//! `Get`/`Update`/`Delete` of an application resolves it, and reports an identifier it holds no
//! application under as exactly that — with this service's own not-found sentence
//! ([`super::application_not_found`]), so the client refuses its own call quoting what the
//! OWNING service answered rather than a sentence of its own.
//!
//! No hop and no socket: the client reaches this seam in process, with none of its own store's
//! guards held, and the write is made under this store's lock alone.
//!
//! [`ApplicationAssociationSummary$ClientId`]: crate::ops::types::ApplicationAssociationSummary

use super::{
    application_association_arn, application_not_found, service_state, ApplicationAssociationRecord,
    ARN_NAMESPACE, DEFAULT_REGION,
};

/// The most application associations this emulator stores at once.
///
/// An EMULATOR bound, not an AWS quota, for the same reason as
/// [`super::client_event_associations::MAX_STORED_EVENT_INTEGRATION_ASSOCIATIONS`]: a record is
/// kept until the client that made it disassociates, so the map a client's associate grows needs
/// a declared ceiling.
pub const MAX_STORED_APPLICATION_ASSOCIATIONS: usize = 1_000;

/// One association as this seam reports it back to the client that made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationAssociated {
    /// The id this service minted for the association, which the client holds to disassociate
    /// again ([`disassociate_application`]).
    pub id: String,
    /// The association's own ARN, as `ListApplicationAssociations` reports it.
    pub arn: String,
    /// The id of the application it is an association of.
    pub application_id: String,
    /// That application's own ARN.
    pub application_arn: String,
}

/// What this service answers a client's associate with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplicationAssociateOutcome {
    /// This service holds the application and now holds the association of it.
    Associated(ApplicationAssociated),
    /// This service STATED it holds no application the identifier names, carrying the sentence
    /// it words its own `ResourceNotFoundException` with for that identifier.
    NoSuchApplication(String),
    /// Nothing was established: this service's store could not be reached at all, or it already
    /// holds as many associations as it keeps. Evidence of nothing, so nothing may be refused
    /// for it.
    Unanswered,
}

/// Associate the application `application_identifier` names with the client `client_id`.
///
/// ONE association per call, identified by the id this service mints for it and hands back: a
/// client holds that id and takes exactly that association back out with it
/// ([`disassociate_application`]), so two of a client's own resources using one application are
/// two associations of it and one of them stopping leaves the other standing.
///
/// Call it with NO guard of the calling service's store held: it locks this store.
pub fn associate_application<Eng: Send + Sync + 'static>(
    engine: &Eng,
    application_identifier: &str,
    client_id: &str,
) -> ApplicationAssociateOutcome {
    let Some(state) = service_state(engine) else {
        return ApplicationAssociateOutcome::Unanswered;
    };
    let mut store = state.lock();
    let Some(application_id) = store.application_id(application_identifier) else {
        return ApplicationAssociateOutcome::NoSuchApplication(application_not_found(
            application_identifier,
        ));
    };
    let Some(application_arn) = store
        .applications
        .get(&application_id)
        .map(|record| record.arn.clone())
    else {
        return ApplicationAssociateOutcome::NoSuchApplication(application_not_found(
            application_identifier,
        ));
    };
    if store.application_associations.len() >= MAX_STORED_APPLICATION_ASSOCIATIONS {
        return ApplicationAssociateOutcome::Unanswered;
    }
    let region = application_region(&application_arn);
    let id = ::uuid::Uuid::new_v4().to_string();
    let arn = application_association_arn(&region, &application_id, &id);
    let record = ApplicationAssociationRecord {
        id: id.clone(),
        arn: arn.clone(),
        application_id: application_id.clone(),
        application_arn: application_arn.clone(),
        client_id: client_id.to_string(),
    };
    store.application_associations.insert(id.clone(), record);
    ApplicationAssociateOutcome::Associated(ApplicationAssociated {
        id,
        arn,
        application_id,
        application_arn,
    })
}

/// Take the association `association_id` back out, reporting whether this service held one.
///
/// Call it with NO guard of the calling service's store held, for the same reason as
/// [`associate_application`].
pub fn disassociate_application<Eng: Send + Sync + 'static>(
    engine: &Eng,
    association_id: &str,
) -> bool {
    let Some(state) = service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    store
        .application_associations
        .remove(association_id)
        .is_some()
}

/// The Region an association's ARN is minted in: the Region the application's own ARN names, and
/// [`DEFAULT_REGION`] when it names none.
///
/// Read through `service_common::arn::region_of`, so a Region field that is not a Region LABEL —
/// one that could re-point or truncate an endpoint's authority — is reported as no Region at all
/// and the default stands in.
fn application_region(application_arn: &str) -> String {
    ::service_common::arn::region_of(application_arn, ARN_NAMESPACE)
        .unwrap_or(DEFAULT_REGION)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{ApplicationSourceConfig, IframeConfig};
    use crate::state::{application_arn, ApplicationRecord, APPLICATION_TYPE_STANDARD};
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::SystemTime;

    /// An engine holding one application in `region` under `id`, as a create would have left it.
    fn engine_with_application(
        region: &str,
        id: &str,
        name: &str,
    ) -> (Arc<::engine::InMemoryEngine>, String) {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let arn = application_arn(region, id);
        let state =
            service_state(&*engine).expect("the shared engine carries this service's store");
        state.lock().applications.insert(
            id.to_string(),
            ApplicationRecord {
                id: id.to_string(),
                arn: arn.clone(),
                name: name.to_string(),
                namespace: format!("{name}-namespace"),
                description: None,
                application_source_config: ApplicationSourceConfig::default(),
                subscriptions: Vec::new(),
                publications: Vec::new(),
                permissions: Vec::new(),
                tags: BTreeMap::new(),
                is_service: false,
                initialization_timeout: None,
                application_config: None,
                iframe_config: IframeConfig::default(),
                application_type: APPLICATION_TYPE_STANDARD.to_string(),
                auth_config: None,
                client_token: None,
                created_time: SystemTime::UNIX_EPOCH,
                last_modified_time: SystemTime::UNIX_EPOCH,
                last_modified_region: region.to_string(),
            },
        );
        (engine, arn)
    }

    /// Which identifier forms a client may associate an application by: the ARN this service
    /// minted and the id it minted, each the resource's own identity.
    #[test]
    fn a_client_associates_an_application_by_either_identifier_form() {
        for (case, region, id) in [
            ("an ARN", "us-east-1", "11111111-2222-3333-4444-555555555555"),
            ("an ARN in another Region", "eu-west-2", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
        ] {
            let (engine, arn) = engine_with_application(region, id, "held");
            for identifier in [arn.as_str(), id] {
                let outcome = associate_application(&*engine, identifier, "a-client");
                let ApplicationAssociateOutcome::Associated(association) = outcome else {
                    panic!("case {case:?} by {identifier:?}: expected the association, got {outcome:?}");
                };
                assert_eq!(
                    (association.application_id.as_str(), association.application_arn.as_str()),
                    (id, arn.as_str()),
                    "case {case:?} by {identifier:?}: the association names its application, got \
                     {association:?}"
                );
                assert!(
                    association.arn.contains(&format!("application-association/{id}/")),
                    "case {case:?} by {identifier:?}: the association's ARN hangs off the \
                     application, got {association:?}"
                );
            }
        }
    }

    /// RULE: every associate is an association of its own, identified by the id this service
    /// minted for it, so two of one client's resources using one application are two
    /// associations of it — and so are two clients'.
    #[test]
    fn each_associate_is_its_own_association() {
        let (engine, arn) = engine_with_application(
            "us-east-1",
            "11111111-2222-3333-4444-555555555555",
            "held",
        );
        let clients = [
            "connect.amazonaws.com",
            "connect.amazonaws.com",
            "wisdom.amazonaws.com",
        ];
        let mut minted: Vec<String> = Vec::new();
        for (index, client) in clients.iter().enumerate() {
            let outcome = associate_application(&*engine, &arn, client);
            let ApplicationAssociateOutcome::Associated(association) = outcome else {
                panic!("case {client:?} #{index}: expected the association, got {outcome:?}");
            };
            assert!(
                !minted.contains(&association.id),
                "case {client:?} #{index}: expected an association of its own, got \
                 {association:?} again"
            );
            minted.push(association.id);
        }
        let state = service_state(&*engine).expect("the store");
        let held: Vec<String> = state
            .lock()
            .application_associations
            .keys()
            .cloned()
            .collect();
        minted.sort();
        assert_eq!(
            held, minted,
            "case {:?}: expected one stored association per associate, got {held:?}",
            "three associates of one application"
        );
    }

    /// RULE: an identifier this service holds no application under is reported as exactly that,
    /// in this service's own not-found wording, and nothing is stored for it.
    #[test]
    fn an_identifier_naming_no_application_is_reported_as_not_found() {
        let (engine, _arn) = engine_with_application(
            "us-east-1",
            "11111111-2222-3333-4444-555555555555",
            "held",
        );
        let cases = [
            ("a deleted application's ARN", application_arn("us-east-1", "99999999-8888-7777-6666-555555555555")),
            ("an id this account never minted", "00000000-0000-0000-0000-000000000000".to_string()),
            ("another vendor's ARN", "arn:aws:wisdom:us-east-1:000000000000:application/EXAMPLE".to_string()),
            ("not an identifier at all", "held".to_string()),
        ];
        for (case, identifier) in cases {
            let outcome = associate_application(&*engine, &identifier, "connect.amazonaws.com");
            assert_eq!(
                outcome,
                ApplicationAssociateOutcome::NoSuchApplication(application_not_found(&identifier)),
                "case {case:?}: expected this service's not-found sentence, got {outcome:?}"
            );
        }
        let state = service_state(&*engine).expect("the store");
        let held = state.lock().application_associations.len();
        assert_eq!(
            held, 0,
            "case {:?}: expected nothing stored for a refused associate, got {held}",
            "every not-found identifier"
        );
    }

    /// RULE: disassociating takes the record back out, and only that record; an association this
    /// service does not hold is reported as held by nobody.
    #[test]
    fn disassociating_takes_exactly_that_association_out() {
        let (engine, arn) = engine_with_application(
            "us-east-1",
            "11111111-2222-3333-4444-555555555555",
            "held",
        );
        let mut ids = Vec::new();
        for client in ["connect.amazonaws.com", "wisdom.amazonaws.com"] {
            let ApplicationAssociateOutcome::Associated(association) =
                associate_application(&*engine, &arn, client)
            else {
                panic!("case {client:?}: the setup associate must be served");
            };
            ids.push(association.id);
        }
        assert!(
            disassociate_application(&*engine, &ids[0]),
            "case {:?}: expected the held association to be removed",
            "the first client's association"
        );
        assert!(
            !disassociate_application(&*engine, &ids[0]),
            "case {:?}: expected a second removal to report nothing held",
            "the same association again"
        );
        let state = service_state(&*engine).expect("the store");
        let left: Vec<String> = state
            .lock()
            .application_associations
            .keys()
            .cloned()
            .collect();
        assert_eq!(
            left,
            vec![ids[1].clone()],
            "case {:?}: expected the other client's association to stand, got {left:?}",
            "one of two removed"
        );
    }
}
