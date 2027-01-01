// SPDX-License-Identifier: CC0-1.0

//! The CONFIGURATION PARAMETERS one session of this data plane has SET.
//!
//! A statement reaches the database through a session, and a session carries the server's
//! configuration parameters: `SET <parameter> TO <value>` changes one of them for that
//! session, `current_setting(<parameter>)` reads it back and the clock readings that are the
//! session's LOCAL time follow the zone it holds. Both engines behind this API run such a
//! statement — it changes no row and returns no result set — so it is run here too rather
//! than handed to the engine behind this data plane, which has no such statement.
//!
//! WHOSE session it is: a call quoting a `transactionId` runs inside the session that
//! transaction holds, so a parameter one of its statements sets is in force for every later
//! statement of it; a call that quotes none is its own session, which ends when the call is
//! answered ([`super::Cluster::run_committed`] opens a fresh one for each). That is what the
//! settings travel with — the copy of the database a transaction writes into
//! ([`super::Database::snapshot`]), never the cluster's committed database.
//!
//! BOUNDED: a session holds at most [`MAX_SESSION_SETTINGS`] parameters, so a stream of
//! `SET`s naming fresh parameters cannot grow it without limit, and each value is bounded by
//! the engine's own value limit, the statement carrying it having been read by the parser
//! first. Nothing here holds a lock while a statement runs: the record is its own small lock,
//! taken to read or write one parameter and released at once.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use super::SqlError;

/// How many configuration parameters one session may hold.
///
/// The same bound the native wire planes of this tree hold a session to
/// (`::service_common::sql_wire_planes::session`), well above the handful a client sets on a
/// connection.
pub(super) const MAX_SESSION_SETTINGS: usize = 64;

/// The configuration parameter whose value is the zone a session reads its local clock in,
/// named where every PostgreSQL surface of this emulator names it.
const TIME_ZONE_PARAMETER: &str = "TimeZone";

/// The parameters one session has SET, shared with the connection's own functions so a
/// `current_setting()` and a clock reading answer what the session holds NOW.
#[derive(Debug, Clone, Default)]
pub(super) struct SessionSettings(Arc<Mutex<BTreeMap<String, String>>>);

impl SessionSettings {
    /// Hold `value` for the parameter `name` for the rest of this session.
    ///
    /// A parameter already held is replaced, so re-setting one costs no room; one past the
    /// bound is refused as this emulator's own capacity, the statement having asked for more
    /// than a session holds.
    pub(super) fn set(&self, name: &str, value: &str) -> Result<(), SqlError> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = held.keys().any(|parameter| parameter.eq_ignore_ascii_case(name));
        if !known && held.len() >= MAX_SESSION_SETTINGS {
            return Err(SqlError::Capacity(format!(
                "this emulator holds at most {MAX_SESSION_SETTINGS} session settings at a time"
            )));
        }
        let key = held
            .keys()
            .find(|parameter| parameter.eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| name.to_string());
        held.insert(key, value.to_string());
        Ok(())
    }

    /// The value this session holds for `name`, and `None` for a parameter it has not set —
    /// whose value is then the server's own ([`::service_common::pg_session_parameters`]).
    ///
    /// Compared without regard to case, which is how a configuration parameter's name is
    /// read.
    pub(super) fn value(&self, name: &str) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(parameter, _)| parameter.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    /// The TIME ZONE this session reads its local clock in: the zone it has set, and the
    /// server's own where it has set none.
    pub(super) fn zone(&self) -> String {
        self.value(TIME_ZONE_PARAMETER).unwrap_or_else(|| {
            ::service_common::pg_session_parameters::session_parameter(TIME_ZONE_PARAMETER)
                .unwrap_or(::service_common::sql_dialect_time::UTC_ZONE)
                .to_string()
        })
    }

    /// Every parameter this session holds, for a session that CONTINUES this one — the copy
    /// of the database a transaction writes into, which its own later statements run against.
    pub(super) fn held(&self) -> BTreeMap<String, String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Carry the parameters of the session `held` came from into this one.
    pub(super) fn carry_over(&self, held: BTreeMap<String, String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = held;
    }

    /// Begin a NEW session on this connection: a parameter an earlier call set is not in
    /// force for a call of its own, so the session it opens starts at the server's own
    /// values.
    pub(super) fn opened_afresh(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a session holds the parameters it has SET — read back without regard to the
    /// case of the name, replaced when set again, carried into a session that continues it
    /// and gone from one opened afresh — and the zone it reads its clock in is the one it
    /// holds, the server's own until it sets one.
    #[test]
    fn a_session_holds_the_parameters_it_has_set() {
        let session = SessionSettings::default();
        assert_eq!(
            session.zone(),
            "UTC",
            "case \"a session that has set nothing\": expected the server's own zone, got {:?}",
            session.zone()
        );
        assert_eq!(
            session.value("TimeZone"),
            None,
            "case \"a session that has set nothing\": expected no parameter of its own"
        );

        session.set("TimeZone", "Asia/Kolkata").expect("the SET runs");
        // (case, the name the reader asks for, the value it must answer)
        for (case, asked, expected) in [
            ("the name as it was set", "TimeZone", Some("Asia/Kolkata")),
            ("the same name in another case", "timezone", Some("Asia/Kolkata")),
            ("a parameter it has not set", "DateStyle", None),
        ] {
            let read = session.value(asked);
            assert_eq!(
                read.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
        assert_eq!(
            session.zone(),
            "Asia/Kolkata",
            "case \"a session that set its zone\": expected the zone it set"
        );

        // Set again under another spelling of the same name: one parameter, the newer value.
        session.set("timezone", "Europe/Berlin").expect("the SET runs");
        assert_eq!(
            session.held().len(),
            1,
            "case \"the same parameter set twice\": expected one parameter, got {:?}",
            session.held()
        );
        assert_eq!(
            session.zone(),
            "Europe/Berlin",
            "case \"the same parameter set twice\": expected the newer value"
        );

        // A session that CONTINUES this one holds what it holds; one opened afresh holds
        // nothing of it.
        let carried = SessionSettings::default();
        carried.carry_over(session.held());
        assert_eq!(
            carried.zone(),
            "Europe/Berlin",
            "case \"a session continuing another\": expected the zone it carried over"
        );
        carried.opened_afresh();
        assert_eq!(
            carried.zone(),
            "UTC",
            "case \"a session opened afresh\": expected the server's own zone"
        );
    }

    /// RULE: a session holds at most [`MAX_SESSION_SETTINGS`] parameters, so a statement
    /// asking for one past that is refused — while setting a parameter it already holds is
    /// always served.
    #[test]
    fn a_session_holds_a_bounded_number_of_parameters() {
        let session = SessionSettings::default();
        for index in 0..MAX_SESSION_SETTINGS {
            session
                .set(&format!("parameter_{index}"), "on")
                .unwrap_or_else(|error| panic!("case \"parameter {index}\": expected it held, got {error:?}"));
        }
        let refused = session.set("one_too_many", "on");
        assert!(
            refused.is_err(),
            "case \"a parameter past the bound\": expected the refusal, got {refused:?}"
        );
        assert!(
            session.set("parameter_0", "off").is_ok(),
            "case \"a parameter it already holds\": expected it served at the bound"
        );
        assert_eq!(
            session.value("parameter_0").as_deref(),
            Some("off"),
            "case \"a parameter it already holds\": expected the newer value"
        );
    }
}
