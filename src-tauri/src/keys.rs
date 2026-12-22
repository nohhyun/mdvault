//! Which key an update has to be signed with.
//!
//! A copy of mdvault is built with one public key. When the key changes, the old one signs the
//! new one, and every later release lists these links. Following them from its own key, a copy
//! of any age arrives at today's key, so it can update straight to the latest version.

use base64::{Engine, prelude::BASE64_STANDARD};
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

/// A public key, and its signature by the key before it. Both as the Tauri CLI writes them.
#[derive(Debug, Clone, Deserialize)]
pub struct Link {
    pub key: String,
    pub signature: String,
}

/// Follows the links, oldest first, starting from `own`. Links from before `own` was made, and
/// any that weren't signed by the key reached so far, lead nowhere and are passed over.
pub fn current_key(own: &str, links: &[Link]) -> String {
    let mut key = own.to_owned();
    for link in links {
        if vouches(&key, link).is_some() {
            key = link.key.clone();
        }
    }
    key
}

fn vouches(key: &str, link: &Link) -> Option<()> {
    let decode = |text: &str| String::from_utf8(BASE64_STANDARD.decode(text).ok()?).ok();
    let signature = Signature::decode(&decode(&link.signature)?).ok()?;
    // A damaged key would lock this copy out.
    PublicKey::decode(&decode(&link.key)?).ok()?;
    PublicKey::decode(&decode(key)?)
        .ok()?
        .verify(link.key.as_bytes(), &signature, false)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};

    struct Key {
        pair: KeyPair,
        public: String,
    }

    fn key() -> Key {
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let public = BASE64_STANDARD.encode(pair.pk.to_box().unwrap().to_string());
        Key { pair, public }
    }

    impl Key {
        fn sign(&self, text: &str) -> String {
            let made = minisign::sign(None, &self.pair.sk, text.as_bytes(), None, None).unwrap();
            BASE64_STANDARD.encode(made.to_string())
        }
        fn vouch(&self, next: &Key) -> Link {
            Link {
                key: next.public.clone(),
                signature: self.sign(&next.public),
            }
        }
    }

    #[test]
    fn every_copy_arrives_at_the_latest_key() {
        let k: Vec<Key> = (0..4).map(|_| key()).collect();
        let links: Vec<Link> = k.windows(2).map(|w| w[0].vouch(&w[1])).collect();
        for own in &k {
            assert_eq!(current_key(&own.public, &links), k[3].public);
        }
        assert_eq!(current_key(&k[0].public, &[]), k[0].public);
    }

    #[test]
    fn nobody_else_can_introduce_a_key() {
        let (own, next, thief) = (key(), key(), key());
        let stays = |link: Link| assert_eq!(current_key(&own.public, &[link]), own.public);
        stays(thief.vouch(&thief));
        // A real signature, moved to another key.
        stays(Link {
            key: thief.public.clone(),
            signature: own.vouch(&next).signature,
        });
        // A real signature of something else, such as an update.
        stays(Link {
            key: thief.public.clone(),
            signature: own.sign("an update"),
        });
        // Signed correctly, but not a key.
        stays(Link {
            key: "junk".into(),
            signature: own.sign("junk"),
        });
        stays(Link {
            key: thief.public.clone(),
            signature: "junk".into(),
        });
        // Links can't be skipped or taken out of order.
        let links = [next.vouch(&thief), own.vouch(&next)];
        assert_eq!(current_key(&own.public, &links), next.public);
        assert_eq!(current_key(&own.public, &links[..1]), own.public);
    }
}
