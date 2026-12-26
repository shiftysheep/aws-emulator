// SPDX-License-Identifier: CC0-1.0

//! THE LAUNCH KEY PAIR'S PUBLIC KEY, AS THE GUEST'S OWN `authorized_keys` FILE.
//!
//! "The name of the key pair … If you do not specify a key pair, you can't connect to the
//! instance unless you choose an AMI that is configured to allow users another way to log in"
//! (`RunInstancesRequest$KeyName`): a launch that NAMES a key pair is how the guest comes up
//! with that key able to log in, and the way a Linux guest holds a key able to log in is the
//! `authorized_keys` file of the user it logs in as — which is exactly the one-line OpenSSH
//! form a key pair's "public key material" (`KeyPairInfo$PublicKey`) is reported in, whichever
//! form it was imported in ([`super::key_pair_import`]).
//!
//! So the key a launch named is installed on the machine's own storage, where a program of the
//! guest reads it: one line, the key the account's key pair holds, under the home directory of
//! the guest's login user ([`guest_authorized_keys_path`]). Nothing is derived from a request
//! and no private key is held anywhere: the line is the key material the account's key pair
//! record already carries, written by the LAUNCH — the one place a launched instance enters
//! this store ([`super::ComAmazonawsEc2Amazonec2State::insert_launched_instance`]), beside the
//! Windows password the same key pair encrypts ([`super::windows_password_data`]) — so every
//! launch path installs it by one rule.
//!
//! It is the machine's own file rather than a value its metadata service publishes: a program
//! of the guest may read it, append to it and replace it, and what it leaves there is what the
//! next boot and the next command see. The install is made once per instance for that reason —
//! a key pair cannot change under a launched instance, and a guest that edited the file keeps
//! its own edit.

use super::{ComAmazonawsEc2Amazonec2State, IMAGE_PLATFORM_WINDOWS};

/// The home directory of the user a Linux guest of this platform logs in as — the one home
/// directory the guests of this emulator have
/// ([`super::guest_console::GUEST_DIRECTORIES`]).
pub const GUEST_LOGIN_HOME: &str = "/home/ec2-user";

/// The directory inside that home where OpenSSH keeps that user's own configuration.
const GUEST_SSH_DIRECTORY: &str = ".ssh";

/// The file inside THAT directory listing the keys authorized to log in as the user, one key
/// per line.
const AUTHORIZED_KEYS_FILE: &str = "authorized_keys";

/// The path a Linux guest of this platform holds its login user's authorized keys at.
///
/// Composed of the three parts above rather than spelled as one path, so nothing here reads as
/// a path on the HOST: this is a path inside one emulated machine's own storage, which lives in
/// this process and nowhere else.
#[must_use]
pub fn guest_authorized_keys_path() -> String {
    format!("{GUEST_LOGIN_HOME}/{GUEST_SSH_DIRECTORY}/{AUTHORIZED_KEYS_FILE}")
}

impl ComAmazonawsEc2Amazonec2State {
    /// Install the public key of the key pair the launch of `instance_id` NAMED into that
    /// machine's authorized keys, for a launch that owes one.
    ///
    /// Nothing is installed for a launch that named no key pair, for one whose key pair this
    /// account no longer holds — there is no key material to install — for a guest that holds
    /// no such file at all (a Windows instance, which authorizes a login by the password its
    /// boot agent generates instead), or for a machine whose storage already carries the file.
    pub(super) fn install_launch_authorized_key(&mut self, instance_id: &str) {
        let path = guest_authorized_keys_path();
        let Some(instance) = self.instances.get(instance_id) else {
            return;
        };
        if instance.guest_files.contains_key(&path) {
            return;
        }
        let runs_windows = instance
            .image_id
            .as_deref()
            .and_then(|image_id| self.images.get(image_id))
            .and_then(|image| image.platform.as_deref())
            .is_some_and(|platform| platform.eq_ignore_ascii_case(IMAGE_PLATFORM_WINDOWS));
        if runs_windows {
            return;
        }
        let Some(key_name) = instance.key_name.clone() else {
            return;
        };
        // The key pair is resolved in the Region the instance runs in, which is the Region its
        // launch named the pair from ([`super::instance_region`]): a key pair of another Region
        // is another Region's resource and authorizes nothing here.
        let region = super::instance_region(instance).to_string();
        let Some(public_key) = self
            .key_pair_id_for_name(&region, &key_name)
            .and_then(|key_pair_id| self.key_pairs.get(&key_pair_id))
            .map(|record| record.public_key.clone())
        else {
            return;
        };
        let Some(instance) = self.instances.get_mut(instance_id) else {
            return;
        };
        // One key, one line: an authorized-keys file holds one key per line, so the file a
        // launch that named one key pair installs is that key's line and a terminator.
        instance
            .guest_files
            .insert(path, format!("{public_key}\n"));
    }
}
