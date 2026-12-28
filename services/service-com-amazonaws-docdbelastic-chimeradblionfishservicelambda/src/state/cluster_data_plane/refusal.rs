// SPDX-License-Identifier: CC0-1.0

//! How an elastic cluster's endpoint REFUSES a command, in the form its clients read.
//!
//! The engine answers a command it will not serve with a reply document carrying `ok: 0`, an
//! `errmsg` and a numeric `code` — never with a closed connection and never with a success. A
//! driver maps that code to an exception type, so a wrong code is a wrong exception in the
//! client, and the sentence is what a person debugging reads.
//!
//! An elastic cluster words some of those refusals differently from an Amazon DocumentDB
//! cluster of instances, so which code, name and sentence one carries is settled here rather
//! than wherever the shared layer settles its own. Whether a reply carries a `codeName` at all
//! is decided REFUSAL BY REFUSAL and never by which endpoint answers it: the member is the name
//! this wire publishes for that refusal's code, so a refusal of a code published under a name
//! carries it ([`authorization_failed`], [`invalid_namespace`]) and one of a code answered with
//! the code alone carries none ([`invalid_auth_mechanism`], the shard-key refusals of
//! [`super::sharding`]).
//!
//! The ones raised by the command layer itself — the handshake, the authorization gate, a
//! command that could not be read — are here; the ones that come with a rule of their own are
//! built beside that rule, with the reading of it ([`super::sharding`]). A refusal the shared
//! command layer raised keeps its own code, name and sentence ([`From<WireFault>`]), because
//! that layer answers for the document engine and not for this endpoint's own rules — so a
//! refusal this endpoint raises through one of that layer's builders ([`failed_to_parse`],
//! [`illegal_operation`], [`command_not_found`]) is answered under the name that builder
//! publishes, whichever of this endpoint's own rules read the command.
//!
//! Reading a reply as a refusal is the same thing the other way round: whether a reply reports
//! the command it answers as having been carried out at all is its `ok`, and nothing else
//! ([`served`]).

use ::bson::Document;
use ::service_com_amazonaws_docdb_amazonrdsv19::state::cluster_data_plane as document_engine;

use document_engine::fault::WireFault;
use document_engine::query;

/// Whether a reply reports the command it answers as having been CARRIED OUT, which is what the
/// `ok` every reply carries says: a reply answering `ok: 0` is a refusal of the WHOLE command, so
/// nothing it names was done, while one answering `ok: 1` is a command that ran, whatever else it
/// reports about the single entries of it.
///
/// A reply carrying no `ok` at all is one the command layer has not stamped yet, and that layer
/// stamps `ok: 1` on it ([`super::commands::answer`]): a refusal carries its `ok: 0` from the
/// moment it is built.
#[must_use]
pub fn served(reply: &Document) -> bool {
    match reply.get("ok") {
        Some(answer) => query::truthy(answer),
        None => true,
    }
}

/// One refusal, as the reply document it becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The numeric `code` a driver branches on.
    pub code: i32,
    /// The `codeName` the reply carries, for a code this engine publishes a name for, and
    /// `None` for one it answers with the code alone.
    pub code_name: Option<&'static str>,
    /// The `errmsg` sentence.
    pub message: String,
}

impl Refusal {
    /// The reply document this refusal is answered with.
    #[must_use]
    pub fn to_reply(&self) -> Document {
        let mut reply = ::bson::doc! {
            "ok": 0.0_f64,
            "errmsg": self.message.clone(),
            "code": self.code,
        };
        if let Some(name) = self.code_name {
            reply.insert("codeName".to_string(), name);
        }
        reply
    }
}

/// A refusal the shared command layer raised, carried on unchanged: that layer answers for the
/// document engine, so its code, its name and its sentence are the answer.
impl From<WireFault> for Refusal {
    fn from(fault: WireFault) -> Self {
        Self {
            code: fault.code,
            code_name: Some(fault.code_name),
            message: fault.message,
        }
    }
}

/// A command sent by a session that has not authenticated.
///
/// The cluster authorizes nothing for a connection that presented no credential, which is what
/// this says: `AuthorizationFailed` and the engine's own sentence, with nothing about which
/// command it was or who the client might have been.
#[must_use]
pub fn authorization_failed() -> Refusal {
    Refusal {
        code: 13,
        code_name: Some("AuthorizationFailed"),
        message: "Authorization failed.".to_string(),
    }
}

/// A `saslStart` naming a mechanism this cluster does not offer. The sentence names the
/// mechanism the request asked for, which is the only variable part.
#[must_use]
pub fn invalid_auth_mechanism(mechanism: &str) -> Refusal {
    Refusal {
        code: 300,
        code_name: None,
        message: format!("Invalid auth mechanism {mechanism}"),
    }
}

/// An exchange begun for a user this cluster does not have: the administrator is the one user
/// an elastic cluster authenticates, so any other name is a user that does not exist.
#[must_use]
pub fn user_does_not_exist() -> Refusal {
    Refusal {
        code: 18,
        code_name: None,
        message: "Cascade Authentication failed. User does not exist".to_string(),
    }
}

/// An exchange whose proof did not hold — the password presented is not this cluster's. The
/// sentence says nothing about which part did not hold.
#[must_use]
pub fn authentication_failed() -> Refusal {
    Refusal {
        code: 18,
        code_name: None,
        message: "Authentication failed.".to_string(),
    }
}

/// A command that could not be read as the command it names.
#[must_use]
pub fn failed_to_parse(message: impl Into<String>) -> Refusal {
    Refusal::from(document_engine::fault::failed_to_parse(message))
}

/// A command that is well formed but cannot be served in the state the cluster is in.
#[must_use]
pub fn illegal_operation(message: impl Into<String>) -> Refusal {
    Refusal::from(document_engine::fault::illegal_operation(message))
}

/// A command this endpoint does not serve.
#[must_use]
pub fn command_not_found(command: &str) -> Refusal {
    Refusal::from(document_engine::fault::command_not_found(command))
}

/// A command naming something that is not a `<database>.<collection>` namespace at all.
#[must_use]
pub fn invalid_namespace(namespace: &str) -> Refusal {
    Refusal {
        code: 73,
        code_name: Some("InvalidNamespace"),
        message: format!("Invalid namespace specified '{namespace}'"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::bson::Bson;

    use crate::state::cluster_data_plane::sharding;

    /// One row of the refusal table: the case, the refusal as this endpoint raises it, the
    /// numeric `code` the reply carries, and the `codeName` it carries — `None` for a code this
    /// wire answers with the code alone.
    type RefusalRow = (&'static str, Refusal, i32, Option<&'static str>);

    /// A `shardCollection` this endpoint refuses, raised through the reading of the command
    /// itself so the refusal is the one a client of that command is answered with.
    fn refused_shard_collection(namespace: &str, command: &Document) -> Refusal {
        let mut volume = document_engine::documents::Volume::default();
        let mut keys = sharding::ShardKeys::default();
        sharding::shard_collection(
            &mut volume,
            &mut keys,
            command,
            &Bson::String(namespace.to_string()),
        )
        .expect_err("the command is one this endpoint refuses")
    }

    /// RULE: whether a refusal's reply carries a `codeName` is decided for that refusal — the
    /// member is there, carrying the name this wire publishes for the refusal's code, exactly
    /// when the refusal has one — and never by which endpoint or which layer answered, so ONE
    /// command is refused with a name by one of its rules and with the code alone by another.
    ///
    /// The rows span what the rule generalises over: which layer words the refusal (this
    /// endpoint's own wording, and one taken from the shared command layer's builders, whose
    /// codes are all published under a name), how it is raised (built here, read off a command
    /// by this endpoint's own rules), and whether the code it carries is published under a name
    /// at all. The three `shardCollection` rows are three rules of the SAME command.
    #[test]
    fn a_refusal_carries_the_name_its_own_code_is_published_under() {
        let two_fields = ::bson::doc! { "key": { "tenant": "hashed", "region": "hashed" } };
        let one_hashed_field = ::bson::doc! { "key": { "tenant": "hashed" } };
        let rows: Vec<RefusalRow> = vec![
            (
                "the authorization gate",
                authorization_failed(),
                13,
                Some("AuthorizationFailed"),
            ),
            (
                "a mechanism this cluster does not offer",
                invalid_auth_mechanism("PLAIN"),
                300,
                None,
            ),
            ("a user that does not exist", user_does_not_exist(), 18, None),
            ("a proof that did not hold", authentication_failed(), 18, None),
            (
                "a command that could not be read",
                failed_to_parse("a command this endpoint could not read"),
                9,
                Some("FailedToParse"),
            ),
            (
                "a command the cluster's state does not admit",
                illegal_operation("a command this cluster will not serve now"),
                20,
                Some("IllegalOperation"),
            ),
            (
                "a command this endpoint does not serve",
                command_not_found("thisCommandIsNotServed"),
                59,
                Some("CommandNotFound"),
            ),
            (
                "a namespace that is no namespace",
                invalid_namespace("orders"),
                73,
                Some("InvalidNamespace"),
            ),
            (
                "shardCollection of a malformed namespace",
                refused_shard_collection("orders", &one_hashed_field),
                73,
                Some("InvalidNamespace"),
            ),
            (
                "shardCollection carrying no key",
                refused_shard_collection("shop.orders", &Document::new()),
                9,
                Some("FailedToParse"),
            ),
            (
                "shardCollection whose key names two fields",
                refused_shard_collection("shop.orders", &two_fields),
                61,
                None,
            ),
        ];
        for (case, refusal, code, name) in &rows {
            let reply = refusal.to_reply();
            assert!(
                !served(&reply),
                "case {case}: expected the reply to report the command as refused, got {reply:?}"
            );
            assert_eq!(
                reply.get_i32("code").ok(),
                Some(*code),
                "case {case}: expected code {code}, got {reply:?}"
            );
            assert_eq!(
                refusal.code_name,
                *name,
                "case {case}: expected the refusal to carry the name {name:?}, got {:?}",
                refusal.code_name
            );
            assert_eq!(
                reply.get_str("codeName").ok(),
                *name,
                "case {case}: expected the reply to carry the name {name:?}, got {reply:?}"
            );
            assert_eq!(
                reply.contains_key("codeName"),
                name.is_some(),
                "case {case}: expected the member to be present {}, got {reply:?}",
                name.is_some()
            );
        }
        // The choice is per refusal and not per endpoint: the SAME command is refused both ways.
        let shard_collection_names: Vec<Option<&str>> = rows
            .iter()
            .filter(|(case, _refusal, _code, _name)| case.starts_with("shardCollection"))
            .map(|(_case, _refusal, _code, name)| *name)
            .collect();
        assert!(
            shard_collection_names.iter().any(Option::is_some)
                && shard_collection_names.iter().any(Option::is_none),
            "expected one command to be refused both with a name and with the code alone, got \
             {shard_collection_names:?}"
        );
    }
}
