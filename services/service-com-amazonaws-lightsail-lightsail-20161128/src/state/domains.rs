// SPDX-License-Identifier: CC0-1.0

//! The stored domain recordset: the DNS zone the account holds, with the entries
//! added to it.

use super::*;

/// The sentence this service refuses an operation addressed at a recordset its
/// zone does not hold with — a repeated `DeleteDomainEntry`, say.
///
/// FIXED text: AWS words this failure the same way whichever entry was
/// addressed, so nothing of the request and nothing of the zone is interpolated
/// into it. It belongs to the zone rather than to one operation, so every call
/// that cannot find an addressed recordset refuses with the one sentence.
pub const NO_SUCH_DOMAIN_RECORD_MESSAGE: &str =
    "Input error: No such domain record found in this domain for this name/type/target \
     combination.";

/// One stored domain recordset: the DNS zone `CreateDomain` created, with the
/// entries the account has added to it.
#[derive(Debug, Clone)]
pub struct StoredDomain {
    /// The domain name the request named, kept verbatim — it is this record's
    /// store key and the `name` every read reports.
    pub name: String,
    pub arn: String,
    pub support_code: String,
    pub created_at_ms: i64,
    pub location: StoredLocation,
    pub tags: Vec<Tag>,
    /// The recordsets held in this zone, newest last. A zone is created with
    /// the records that make it a zone at all — its four name servers and its
    /// start of authority ([`provisioned_domain_entries`]) — and
    /// `CreateDomainEntry` is what adds any further entry to it.
    pub entries: Vec<DomainEntry>,
}

impl StoredDomain {
    /// This record as the modelled `Domain`.
    pub fn view(&self) -> Domain {
        Domain {
            name: Some(self.name.clone()),
            arn: Some(self.arn.clone()),
            support_code: Some(self.support_code.clone()),
            created_at: Some(timestamp(self.created_at_ms)),
            location: Some(self.location.view()),
            resource_type: Some(RESOURCE_TYPE_DOMAIN.to_string()),
            tags: Some(self.tags.clone()),
            domain_entries: Some(self.entries.clone()),
            registered_domain_delegation_info: Some(registered_domain_delegation_info()),
        }
    }
}

/// The id of one recordset entry of the zone `domain_name`: "the ID of the
/// domain recordset entry" (`DomainEntry$id`), the value `UpdateDomainEntry` and
/// `DeleteDomainEntry` address that entry by.
///
/// The id is the SERVICE's own handle on the RECORDSET — the name, the type and
/// the target that make the entry what it is, in the zone that holds it — written
/// as the NUMBER this service keys such a handle by: a decimal integer of
/// [`DOMAIN_ENTRY_ID_DIGITS`] digits, the width the service writes one in. It is
/// not an identifier of this emulator's record keeping: a value of the form this
/// store keys its own records by would publish, in a member whose purpose is to
/// address a DNS recordset, the id a caller already reads in the resource's ARN.
///
/// It is cut from a ONE-WAY digest of the recordset and of the handle `minted`
/// the zone drew for the entry, so one entry keeps one id for as long as it is in
/// the zone (an update of its values keeps the id it entered with), two entries
/// of one zone do not collide — not even when a recordset an update moved an
/// entry off is later created again, because the handle drawn for it differs —
/// and nothing of the store can be read back out of it.
pub fn domain_entry_id(
    domain_name: &str,
    name: &str,
    entry_type: &str,
    target: &str,
    minted: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(DOMAIN_ENTRY_ID_LABEL);
    for part in [domain_name, name, entry_type, target, minted] {
        hasher.update((part.len() as u64).to_be_bytes());
        hasher.update(part.to_ascii_lowercase().as_bytes());
    }
    let digest = hasher.finalize();
    let mut key = [0_u8; 4];
    key.copy_from_slice(&digest[..4]);
    // Every id is written in the one width the service writes them in, so the
    // digest is taken into the range those digits hold rather than published as
    // whatever number its bytes happen to be.
    let span = u64::from(u32::MAX) - DOMAIN_ENTRY_ID_FLOOR + 1;
    (DOMAIN_ENTRY_ID_FLOOR + u64::from(u32::from_be_bytes(key)) % span).to_string()
}

/// Domain separation for the digest a domain entry's id is cut from
/// ([`domain_entry_id`]), so no other value this store digests from the same
/// strings can coincide with one.
const DOMAIN_ENTRY_ID_LABEL: &[u8] = b"lightsail-domain-entry-id";

/// How many decimal digits a domain entry's id carries: 10.
const DOMAIN_ENTRY_ID_DIGITS: u32 = 10;

/// The smallest number of [`DOMAIN_ENTRY_ID_DIGITS`] digits, which is where the
/// ids a zone's entries carry start.
const DOMAIN_ENTRY_ID_FLOOR: u64 = 10_u64.pow(DOMAIN_ENTRY_ID_DIGITS - 1);

/// "An object that describes the state of the Route 53 domain delegation to a
/// Lightsail DNS zone" (`Domain$registeredDomainDelegationInfo`), for a zone no
/// Route 53 registered domain has been delegated to.
///
/// The object is REPORTED, with both of its members present and each of them
/// empty: the structure describes two pieces of work Lightsail does when a
/// registered domain is delegated to a zone — writing the zone's name servers
/// onto the registered domain (`nameServersUpdateState`) and removing the
/// Route 53 hosted zone that domain used before (`r53HostedZoneDeletionState`)
/// — and neither has been asked for on a zone created through `CreateDomain`.
/// So each state carries NO status code and NO message, which is what "nothing
/// has happened yet" is: a code would name a run of work that never started,
/// and leaving the objects out would read as "this zone has no delegation
/// state" to a client that walks into them.
///
/// Delegating a Route 53 registered domain is done in Route 53, which this
/// emulator does not serve, so no call of this service moves either state off
/// empty.
pub fn registered_domain_delegation_info() -> RegisteredDomainDelegationInfo {
    RegisteredDomainDelegationInfo {
        name_servers_update_state: Some(NameServersUpdateState::default()),
        r53_hosted_zone_deletion_state: Some(R53HostedZoneDeletionState::default()),
    }
}

/// How many name servers a DNS zone is delegated to.
///
/// FOUR: a Lightsail DNS zone is a Route 53 hosted zone, and "Amazon Route 53
/// assigns four name servers to the hosted zone", one in each of the top-level
/// domains those name servers are published under ([`NAME_SERVER_TLDS`]) — a
/// delegation spread across four TLDs so the zone stays reachable when one of
/// them is not.
pub const ZONE_NAME_SERVER_COUNT: usize = 4;

/// The top-level domains a zone's name servers are published under, in the
/// order the delegation set lists them.
///
/// Route 53's name servers are published in these four TLDs (`com`, `net`,
/// `org` and `co.uk`) and a zone's delegation takes one server from each, which
/// is why there are exactly [`ZONE_NAME_SERVER_COUNT`] of them.
pub const NAME_SERVER_TLDS: [&str; ZONE_NAME_SERVER_COUNT] = ["com", "net", "org", "co.uk"];

/// How many name servers one of those TLDs publishes: the `ns-<n>` half of a
/// name server's host name runs `1..=2048`, as the published form
/// `ns-2048.awsdns-64.net` shows.
const NAME_SERVERS_PER_TLD: u32 = 2_048;

/// How many `awsdns-<nn>` zones one TLD publishes: the second half of a name
/// server's host name runs `00..=64`, from the same published form.
const AWSDNS_ZONES_PER_TLD: u32 = 64;

/// The name servers the zone `domain_name` is delegated to, in the order a read
/// of the zone reports them.
///
/// Each is a host name of the published `ns-<n>.awsdns-<nn>.<tld>.` form — the
/// form the modelled `DomainEntry$target` documentation names as "AWS name
/// server (`ns-111.awsdns-22.com.`)" — one per [`NAME_SERVER_TLDS`] entry,
/// fully qualified with the trailing dot a name server record carries.
///
/// WHICH servers a zone is delegated to is the service's own assignment, so it
/// is DERIVED from the zone's own name rather than drawn per call: every later
/// read of the zone reports the same delegation, and two zones of one account
/// are delegated independently.
pub fn zone_name_servers(domain_name: &str) -> Vec<String> {
    let digest = Sha256::digest(domain_name.to_ascii_lowercase().as_bytes());
    NAME_SERVER_TLDS
        .iter()
        .enumerate()
        .map(|(index, tld)| {
            let server = u32::from_be_bytes([
                0,
                0,
                digest[index * 2],
                digest[index * 2 + 1],
            ]) % NAME_SERVERS_PER_TLD
                + 1;
            let zone = u32::from(digest[index * 2 + 8]) % AWSDNS_ZONES_PER_TLD;
            format!("ns-{server}.awsdns-{zone:02}.{tld}.")
        })
        .collect()
}

/// The `target` of a zone's start-of-authority record, whose first name server
/// is `primary_name_server`.
///
/// An SOA record's value is the zone's primary name server, the mailbox of the
/// party responsible for the zone, and then the five numbers a resolver caches
/// the zone by: the serial number, the refresh, retry and expiry intervals and
/// the minimum TTL. The mailbox and those five numbers are the ones Route 53
/// writes into the SOA record of every hosted zone it creates
/// (`awsdns-hostmaster.amazon.com. 1 7200 900 1209600 86400`), so a resolver
/// reading this zone is told what it is told about a Route 53 zone; the primary
/// name server is this zone's own first one ([`zone_name_servers`]).
fn zone_start_of_authority(primary_name_server: &str) -> String {
    format!("{primary_name_server} awsdns-hostmaster.amazon.com. 1 7200 900 1209600 86400")
}

/// The recordsets a zone is CREATED with: one `NS` entry per name server the
/// zone is delegated to, then the zone's `SOA` entry.
///
/// A DNS zone is not a zone until it says who answers for it: the name server
/// records are the delegation itself — a zone with none cannot be delegated to
/// at all, and a client that reads them to point a registrar at the zone finds
/// nothing — and the start of authority is what a resolver reads the zone's
/// serial and caching intervals from. Lightsail provisions both when it creates
/// the zone, so they are entries of the stored record from the instant
/// `CreateDomain` returns rather than something a caller has to add.
///
/// Every entry is at the zone APEX (its `name` is the zone's own name) and
/// none of them is an alias (`isAlias` is false): an alias record points at
/// another Amazon Web Services resource, and these point at name servers.
/// `id` is the service's own handle on the recordset the entry is
/// ([`domain_entry_id`]), minted from the handle `mint` draws exactly as the id
/// of an entry `CreateDomainEntry` appends is — the ids are what
/// `UpdateDomainEntry` and `DeleteDomainEntry` address an entry by.
pub fn provisioned_domain_entries(
    domain_name: &str,
    mut mint: impl FnMut() -> String,
) -> Vec<DomainEntry> {
    let name_servers = zone_name_servers(domain_name);
    let soa = name_servers
        .first()
        .map(|primary| zone_start_of_authority(primary));
    name_servers
        .iter()
        .map(|target| (DOMAIN_ENTRY_TYPE_NS, target.clone()))
        .chain(soa.map(|target| (DOMAIN_ENTRY_TYPE_SOA, target)))
        .map(|(entry_type, target)| DomainEntry {
            id: Some(domain_entry_id(
                domain_name,
                domain_name,
                entry_type,
                &target,
                &mint(),
            )),
            name: Some(domain_name.to_string()),
            target: Some(target),
            is_alias: Some(false),
            r#type: Some(entry_type.to_string()),
            // The modelled `DomainEntry$options` member is marked deprecated
            // and documented "(Discontinued) The options for the domain
            // entry", so a provisioned entry carries none either.
            options: None,
        })
        .collect()
}
