// SPDX-License-Identifier: CC0-1.0

//! The Linux KERNEL CAPABILITIES a container definition adds to or drops from the set Docker
//! gives it, and the names those two members take.
//!
//! `KernelCapabilities$add` and `$drop` each publish the same closed catalog in their own docs
//! — "Valid values: `"ALL" | "AUDIT_CONTROL" | "AUDIT_WRITE" | ... | "WAKE_ALARM"`"
//! (`smithy_query(query="shape",shape="KernelCapabilities")`) — and the model targets a plain
//! `StringList` for both, so the generated request walk has nothing to hold a value to. The
//! names are the `capabilities(7)` ones WITHOUT the kernel's `CAP_` prefix, which is the
//! spelling the Docker `--cap-add`/`--cap-drop` options those members map to take; a name
//! outside the catalog names no capability Amazon ECS could give or take away.
//!
//! Read for every registration that carries container definitions through the view that
//! weighs a container's whole `linuxParameters` ([`super::linux_parameters`]).
//!
//! The names are also what the SET a container really holds is assembled from
//! ([`granted_capability_mask`]): `add` is "the Linux capabilities for the container that have
//! been added to the default configuration provided by Docker" and `drop` the ones "removed
//! from" it, so the set is that default with each member applied — and the bit each name stands
//! for ([`KERNEL_CAPABILITY_BITS`]) is the numbering a program reads its own set back in
//! ([`super::container_procfs`]).

use crate::ops::types::KernelCapabilities;

/// Every Linux capability name `KernelCapabilities$add` and `$drop` accept, as those members
/// publish them: `ALL`, which stands for the whole default set, and the 37 individual
/// capabilities, in the order the docs list them.
pub const KERNEL_CAPABILITY_VALUES: [&str; 38] = [
    "ALL",
    "AUDIT_CONTROL",
    "AUDIT_WRITE",
    "BLOCK_SUSPEND",
    "CHOWN",
    "DAC_OVERRIDE",
    "DAC_READ_SEARCH",
    "FOWNER",
    "FSETID",
    "IPC_LOCK",
    "IPC_OWNER",
    "KILL",
    "LEASE",
    "LINUX_IMMUTABLE",
    "MAC_ADMIN",
    "MAC_OVERRIDE",
    "MKNOD",
    "NET_ADMIN",
    "NET_BIND_SERVICE",
    "NET_BROADCAST",
    "NET_RAW",
    "SETFCAP",
    "SETGID",
    "SETPCAP",
    "SETUID",
    "SYS_ADMIN",
    "SYS_BOOT",
    "SYS_CHROOT",
    "SYS_MODULE",
    "SYS_NICE",
    "SYS_PACCT",
    "SYS_PTRACE",
    "SYS_RAWIO",
    "SYS_RESOURCE",
    "SYS_TIME",
    "SYS_TTY_CONFIG",
    "SYSLOG",
    "WAKE_ALARM",
];

/// The BIT each of those names stands for in a capability set, as `capabilities(7)` numbers
/// them — the numbering the kernel writes a set out in, which is what a program reading its own
/// set back takes a name apart with.
///
/// The names are this API's ([`KERNEL_CAPABILITY_VALUES`]) without `ALL`, which stands for the
/// whole set rather than for one capability; each is paired with the value `CAP_<name>` has in
/// the kernel's own list, so a bit a reader finds set names the capability its definition
/// configured and no other.
pub const KERNEL_CAPABILITY_BITS: [(&str, u32); 37] = [
    ("CHOWN", 0),
    ("DAC_OVERRIDE", 1),
    ("DAC_READ_SEARCH", 2),
    ("FOWNER", 3),
    ("FSETID", 4),
    ("KILL", 5),
    ("SETGID", 6),
    ("SETUID", 7),
    ("SETPCAP", 8),
    ("LINUX_IMMUTABLE", 9),
    ("NET_BIND_SERVICE", 10),
    ("NET_BROADCAST", 11),
    ("NET_ADMIN", 12),
    ("NET_RAW", 13),
    ("IPC_LOCK", 14),
    ("IPC_OWNER", 15),
    ("SYS_MODULE", 16),
    ("SYS_RAWIO", 17),
    ("SYS_CHROOT", 18),
    ("SYS_PTRACE", 19),
    ("SYS_PACCT", 20),
    ("SYS_ADMIN", 21),
    ("SYS_BOOT", 22),
    ("SYS_NICE", 23),
    ("SYS_RESOURCE", 24),
    ("SYS_TIME", 25),
    ("SYS_TTY_CONFIG", 26),
    ("MKNOD", 27),
    ("LEASE", 28),
    ("AUDIT_WRITE", 29),
    ("AUDIT_CONTROL", 30),
    ("SETFCAP", 31),
    ("MAC_OVERRIDE", 32),
    ("MAC_ADMIN", 33),
    ("SYSLOG", 34),
    ("WAKE_ALARM", 35),
    ("BLOCK_SUSPEND", 36),
];

/// The value both members spell for the WHOLE set rather than for one capability, which
/// `add` grants all of and `drop` takes all of away.
pub const CAPABILITY_ALL: &str = "ALL";

/// The capabilities a container is given before its definition configures anything: `add` is
/// "the Linux capabilities for the container that have been added to the default configuration
/// provided by Docker" and `drop` the ones "removed from" it, so the set a container starts
/// with is that default configuration — the capabilities a container runtime leaves a container
/// with when nothing asks it for more or fewer.
pub const DEFAULT_CONTAINER_CAPABILITIES: [&str; 14] = [
    "CHOWN",
    "DAC_OVERRIDE",
    "FOWNER",
    "FSETID",
    "KILL",
    "SETGID",
    "SETUID",
    "SETPCAP",
    "NET_BIND_SERVICE",
    "NET_RAW",
    "SYS_CHROOT",
    "MKNOD",
    "AUDIT_WRITE",
    "SETFCAP",
];

/// The bit `name` stands for, and `None` for a name that stands for no single capability —
/// [`CAPABILITY_ALL`], and a name outside the catalog, which names no capability at all
/// ([`kernel_capabilities_violation`] is where such a name is refused).
#[must_use]
pub fn kernel_capability_bit(name: &str) -> Option<u32> {
    KERNEL_CAPABILITY_BITS
        .into_iter()
        .find(|(capability, _)| *capability == name)
        .map(|(_, bit)| bit)
}

/// The set holding every capability this API names, which is what [`CAPABILITY_ALL`] stands
/// for.
#[must_use]
pub fn all_capabilities_mask() -> u64 {
    KERNEL_CAPABILITY_BITS
        .into_iter()
        .fold(0, |mask, (_, bit)| mask | (1_u64 << bit))
}

/// The set a container `capabilities` configures: the default a container runtime gives one
/// ([`DEFAULT_CONTAINER_CAPABILITIES`]), with what `drop` names taken out of it and what `add`
/// names put in.
///
/// The members are applied in that order, which is the order the options they map to are
/// applied in: `--cap-drop ALL` beside `--cap-add <name>` leaves the container with that one
/// capability, which it could not if the drop were applied last. [`CAPABILITY_ALL`] in either
/// member stands for every capability the members name ([`all_capabilities_mask`]), and a name
/// outside the catalog names no capability, so it moves no bit.
#[must_use]
pub fn granted_capability_mask(capabilities: Option<&KernelCapabilities>) -> u64 {
    let mut mask = DEFAULT_CONTAINER_CAPABILITIES
        .into_iter()
        .filter_map(kernel_capability_bit)
        .fold(0_u64, |mask, bit| mask | (1_u64 << bit));
    let Some(capabilities) = capabilities else {
        return mask;
    };
    for name in capabilities.drop.iter().flatten() {
        if name == CAPABILITY_ALL {
            mask = 0;
        } else if let Some(bit) = kernel_capability_bit(name) {
            mask &= !(1_u64 << bit);
        }
    }
    for name in capabilities.add.iter().flatten() {
        if name == CAPABILITY_ALL {
            mask = all_capabilities_mask();
        } else if let Some(bit) = kernel_capability_bit(name) {
            mask |= 1_u64 << bit;
        }
    }
    mask
}

/// The member that ADDS capabilities to the default set, as the API spells it.
pub const CAPABILITIES_ADD_MEMBER: &str = "add";

/// The member that REMOVES them from it.
pub const CAPABILITIES_DROP_MEMBER: &str = "drop";

/// `ClientException$message` for capability names that name no Linux capability, reported
/// against the member they came in on.
///
/// Amazon ECS states the member and then the names it did not recognise, in the order the
/// request listed them — the only values a caller has to change — and nothing else of the
/// request. RECORDED behaviour.
pub fn unrecognized_capabilities_message(member: &str, rejected: &[&str]) -> String {
    format!(
        "Unrecognized Linux capabilities in {member}: [{}]",
        rejected.join(", ")
    )
}

/// The first of a container's two capability lists that names a capability outside the
/// catalog, stated as the refusal's message — or `None` when every name in both is one
/// [`KERNEL_CAPABILITY_VALUES`] holds (and for a container that configures none).
///
/// The members are examined in the order the shape declares them, `add` before `drop`, and
/// the message carries EVERY unrecognised name of the member at fault rather than only the
/// first: they are all names the caller has to change.
pub fn kernel_capabilities_violation(capabilities: Option<&KernelCapabilities>) -> Option<String> {
    let capabilities = capabilities?;
    for (member, names) in [
        (CAPABILITIES_ADD_MEMBER, capabilities.add.as_deref()),
        (CAPABILITIES_DROP_MEMBER, capabilities.drop.as_deref()),
    ] {
        let rejected: Vec<&str> = names
            .unwrap_or_default()
            .iter()
            .map(String::as_str)
            .filter(|name| !KERNEL_CAPABILITY_VALUES.contains(name))
            .collect();
        if !rejected.is_empty() {
            return Some(unrecognized_capabilities_message(member, &rejected));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `capabilities` configuration naming `add` and `drop` as given.
    fn capabilities(add: &[&str], drop: &[&str]) -> KernelCapabilities {
        KernelCapabilities {
            add: Some(add.iter().map(|name| (*name).to_string()).collect()),
            drop: Some(drop.iter().map(|name| (*name).to_string()).collect()),
        }
    }

    /// RULE: a name the catalog holds is accepted, in either member; one it does not is
    /// refused against the member it came in on.
    #[test]
    fn a_capability_outside_the_catalog_is_refused_against_its_member() {
        // A catalog entry the issue this rule was found on did not cite, read off the
        // member's own doc ([`KERNEL_CAPABILITY_VALUES`]).
        let accepted = capabilities(&["NET_BIND_SERVICE"], &["MKNOD", "ALL"]);
        let answer = kernel_capabilities_violation(Some(&accepted));
        assert!(
            answer.is_none(),
            "case \"catalog names\": expected the configuration to be accepted, got {answer:?}"
        );

        // (case, add, drop, the sentence the refusal carries)
        let rows: &[(&str, &[&str], &[&str], &str)] = &[
            (
                "a CAP_-prefixed name in add",
                &["CAP_SYS_ADMIN"],
                &[],
                "Unrecognized Linux capabilities in add: [CAP_SYS_ADMIN]",
            ),
            (
                "a CAP_-prefixed name in drop",
                &[],
                &["CAP_MKNOD"],
                "Unrecognized Linux capabilities in drop: [CAP_MKNOD]",
            ),
            (
                "a lower-case name",
                &["sys_ptrace"],
                &[],
                "Unrecognized Linux capabilities in add: [sys_ptrace]",
            ),
            (
                "two unrecognised names in one member",
                &["CAP_CHOWN", "NOT_A_CAPABILITY"],
                &[],
                "Unrecognized Linux capabilities in add: [CAP_CHOWN, NOT_A_CAPABILITY]",
            ),
            (
                "a recognised name beside an unrecognised one",
                &["CHOWN", "CAP_KILL"],
                &[],
                "Unrecognized Linux capabilities in add: [CAP_KILL]",
            ),
            (
                "add recognised and drop not",
                &["CHOWN"],
                &["CAP_KILL"],
                "Unrecognized Linux capabilities in drop: [CAP_KILL]",
            ),
        ];
        for (case, add, drop, message) in rows {
            let configured = capabilities(add, drop);
            let answer = kernel_capabilities_violation(Some(&configured));
            assert_eq!(
                answer.as_deref(),
                Some(*message),
                "case {case:?}: expected {message:?}, got {answer:?}"
            );
        }
    }

    /// RULE: a container that configures no capabilities at all breaks nothing.
    #[test]
    fn an_unconfigured_container_is_accepted() {
        for (case, configured) in [
            ("no capabilities member", None),
            (
                "both lists absent",
                Some(KernelCapabilities {
                    add: None,
                    drop: None,
                }),
            ),
            ("both lists empty", Some(capabilities(&[], &[]))),
        ] {
            let answer = kernel_capabilities_violation(configured.as_ref());
            assert!(
                answer.is_none(),
                "case {case:?}: expected the configuration to be accepted, got {answer:?}"
            );
        }
    }

    /// RULE: every name the members publish stands for one capability bit — except `ALL`,
    /// which stands for the whole set — so no name of the catalog is one a set could not be
    /// read or written with.
    #[test]
    fn every_catalog_name_but_all_stands_for_a_bit() {
        for name in KERNEL_CAPABILITY_VALUES {
            let bit = kernel_capability_bit(name);
            if name == CAPABILITY_ALL {
                assert!(
                    bit.is_none(),
                    "case {name:?}: the whole set is no single capability, got {bit:?}"
                );
                continue;
            }
            assert!(
                bit.is_some(),
                "case {name:?}: expected the bit {name} stands for, got none"
            );
        }
        let mut bits: Vec<u32> = KERNEL_CAPABILITY_BITS
            .into_iter()
            .map(|(_, bit)| bit)
            .collect();
        bits.sort_unstable();
        bits.dedup();
        assert_eq!(
            bits.len(),
            KERNEL_CAPABILITY_BITS.len(),
            "two names must not stand for one bit, got {bits:?}"
        );
    }

    /// RULE: the set a container holds is the default a container runtime gives one, with what
    /// `drop` names taken out and what `add` names put in — in that order.
    ///
    /// The rows span what the rule generalises over: a container that configures nothing, one
    /// that adds the capability Fargate allows, one that adds another, one that drops one of
    /// the default set, one that drops a capability the default set does not hold, both members
    /// at once, and the whole set in either member.
    #[test]
    fn the_set_is_the_default_with_the_members_applied() {
        /// The bit a name stands for, read through the catalog rather than written out again.
        fn bit_of(name: &str) -> u64 {
            1_u64 << kernel_capability_bit(name).expect("a catalog name")
        }
        let default = granted_capability_mask(None);
        // The default configuration a container runtime provides, as a container reports it:
        // the fourteen capabilities [`DEFAULT_CONTAINER_CAPABILITIES`] names and nothing else.
        assert_eq!(
            default, 0x0000_0000_a804_25fb,
            "expected the runtime's default set, got {default:#018x}"
        );

        // (case, add, drop, the set the container then holds)
        let rows: &[(&str, &[&str], &[&str], u64)] = &[
            ("nothing configured", &[], &[], default),
            (
                "the capability Fargate allows",
                &["SYS_PTRACE"],
                &[],
                default | bit_of("SYS_PTRACE"),
            ),
            (
                "another capability",
                &["NET_ADMIN"],
                &[],
                default | bit_of("NET_ADMIN"),
            ),
            ("one the default set already holds", &["CHOWN"], &[], default),
            ("a dropped default", &[], &["MKNOD"], default & !bit_of("MKNOD")),
            (
                "a dropped capability the default set never held",
                &[],
                &["SYS_PTRACE"],
                default,
            ),
            (
                "both members at once",
                &["SYS_PTRACE"],
                &["NET_RAW"],
                (default & !bit_of("NET_RAW")) | bit_of("SYS_PTRACE"),
            ),
            (
                "the whole set added",
                &[CAPABILITY_ALL],
                &[],
                all_capabilities_mask(),
            ),
            ("the whole set dropped", &[], &[CAPABILITY_ALL], 0),
            (
                "the whole set dropped and one put back",
                &["NET_ADMIN"],
                &[CAPABILITY_ALL],
                bit_of("NET_ADMIN"),
            ),
            // A name outside the catalog names no capability, so it moves no bit: that
            // registration is refused by the rule above instead.
            ("a name no catalog holds", &["CAP_SYS_PTRACE"], &[], default),
        ];
        for (case, add, drop, expected) in rows {
            let configured = capabilities(add, drop);
            let mask = granted_capability_mask(Some(&configured));
            assert_eq!(
                mask, *expected,
                "case {case:?}: expected {expected:#018x}, got {mask:#018x}"
            );
        }
    }
}
