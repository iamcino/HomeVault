//! Giving one item to another member of the server: a person or an agent.
//!
//! Every member has an [`Identity`]. Sharing seals the item key to the
//! receiver's public key with HPKE (RFC 9180) in its authenticated mode, so
//! the server can neither read the key nor hand out one the owner did not share.
//!
//! That only holds if each side has the other's real public key. The server
//! passes the keys along, so clients must keep the first one they see, refuse a
//! changed one, and let people compare [`PublicKey::fingerprint`].
//!
//! The server enforces who may still fetch a share and until when. Taking a
//! share back cannot undo what was already read: replace the item key, and tell
//! the owner to change the password itself.

use data_encoding::BASE32_NOPAD;
use hpke::{
    aead::ChaCha20Poly1305, kdf::HkdfSha256, kem::X25519HkdfSha256, Deserializable, Kem as _,
    OpModeR, OpModeS, Serializable,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    keys::{ItemKey, VaultKey},
    seal::{self, random},
    Error, Result,
};

type Kem = X25519HkdfSha256;
type Private = <Kem as hpke::Kem>::PrivateKey;
type Public = <Kem as hpke::Kem>::PublicKey;
type Encapped = <Kem as hpke::Kem>::EncappedKey;

const VERSION: u8 = 1;
const ENCAPPED_LEN: usize = 32;

/// The key pair that receives shares and proves who sent them.
#[derive(Clone)]
pub struct Identity {
    private: Private,
    public: Public,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PublicKey([u8; 32]);

/// What a share is for. All of it is authenticated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share {
    pub from: Uuid,
    pub to: Uuid,
    pub item: Uuid,
}

impl Identity {
    pub fn generate() -> Result<Self> {
        let seed = Zeroizing::new(random::<32>()?);
        let (private, public) = Kem::derive_keypair(&*seed);
        Ok(Self { private, public })
    }

    /// For an agent, which has no master password: its private key is kept by
    /// the operating system or in a file only it can read.
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self> {
        let private = Private::from_bytes(bytes).map_err(|_| Error::Format)?;
        let public = Kem::sk_to_pk(&private);
        Ok(Self { private, public })
    }

    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.private.to_bytes().into())
    }

    pub fn public(&self) -> PublicKey {
        PublicKey(self.public.to_bytes().into())
    }

    /// For a person: the identity is stored on the server, sealed.
    pub fn wrap(&self, with: &VaultKey, account: Uuid) -> Result<Vec<u8>> {
        seal::seal(with.as_bytes(), &context(account), &*self.to_bytes())
    }

    pub fn unwrap(wrapped: &[u8], with: &VaultKey, account: Uuid) -> Result<Self> {
        let plain = seal::open(with.as_bytes(), &context(account), wrapped)?;
        Self::from_bytes(plain.as_slice().try_into().map_err(|_| Error::Format)?)
    }

    pub fn share(&self, key: &ItemKey, receiver: &PublicKey, share: Share) -> Result<Vec<u8>> {
        self.send(receiver, &share.context(), key.as_bytes())
    }

    /// Fails unless `sender` made this share, for this receiver and this item.
    pub fn accept(&self, sealed: &[u8], sender: &PublicKey, share: Share) -> Result<ItemKey> {
        self.receive(sender, &share.context(), sealed)?
            .as_slice()
            .try_into()
            .map(ItemKey::from_bytes)
            .map_err(|_| Error::Format)
    }

    /// Seals a message that only `receiver` can open. `context` says what the
    /// message is for; each use needs one that no other use has.
    pub fn send(&self, receiver: &PublicKey, context: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let (encapped, body) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Kem>(
            &OpModeS::Auth((self.private.clone(), self.public.clone())),
            &receiver.parse()?,
            context,
            plain,
            &[],
        )
        .map_err(|_| Error::Format)?;
        let mut out = vec![VERSION];
        out.extend_from_slice(&encapped.to_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Fails unless `sender` sealed this message for this identity.
    pub fn receive(
        &self,
        sender: &PublicKey,
        context: &[u8],
        sealed: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>> {
        if sealed.len() < 1 + ENCAPPED_LEN || sealed[0] != VERSION {
            return Err(Error::Format);
        }
        let (encapped, body) = sealed[1..].split_at(ENCAPPED_LEN);
        hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, Kem>(
            &OpModeR::Auth(sender.parse()?),
            &self.private,
            &Encapped::from_bytes(encapped).map_err(|_| Error::Format)?,
            context,
            body,
            &[],
        )
        .map(Zeroizing::new)
        .map_err(|_| Error::Decrypt)
    }
}

impl PublicKey {
    fn parse(&self) -> Result<Public> {
        Public::from_bytes(&self.0).map_err(|_| Error::Format)
    }

    /// Short enough to compare by eye, 100 bits: `ABCDE-FGHIJ-KLMNO-PQRST`.
    pub fn fingerprint(&self) -> String {
        let text = BASE32_NOPAD.encode(&Sha256::digest(self.0));
        [&text[..5], &text[5..10], &text[10..15], &text[15..20]].join("-")
    }
}

impl Share {
    fn context(&self) -> Vec<u8> {
        [
            b"home-vault/share/v1".as_slice(),
            self.from.as_bytes(),
            self.to.as_bytes(),
            self.item.as_bytes(),
        ]
        .concat()
    }
}

fn context(account: Uuid) -> Vec<u8> {
    [b"identity".as_slice(), account.as_bytes()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{Item, Place};

    fn share() -> Share {
        Share {
            from: Uuid::from_u128(1),
            to: Uuid::from_u128(2),
            item: Uuid::from_u128(3),
        }
    }

    /// Owner, agent, and an item key sealed from one to the other.
    fn shared() -> (Identity, Identity, ItemKey, Vec<u8>) {
        let (owner, agent) = (Identity::generate().unwrap(), Identity::generate().unwrap());
        let key = ItemKey::generate().unwrap();
        let sealed = owner.share(&key, &agent.public(), share()).unwrap();
        (owner, agent, key, sealed)
    }

    #[test]
    fn an_agent_opens_the_shared_item_and_no_other() {
        let (owner, agent, key, sealed) = shared();
        let place = |item| Place {
            account: share().from,
            item,
            revision: 1,
        };
        let item = Item {
            name: "API".into(),
            ..Item::default()
        };
        let content = item
            .seal(&key, place(share().item), &VaultKey::from_bytes([7; 32]))
            .unwrap();
        let hidden_at = place(Uuid::from_u128(4));
        let hidden = item
            .seal(
                &ItemKey::generate().unwrap(),
                hidden_at,
                &VaultKey::from_bytes([7; 32]),
            )
            .unwrap();

        let got = agent.accept(&sealed, &owner.public(), share()).unwrap();
        assert!(Item::open(&content, &got, place(share().item)).unwrap() == item);
        assert!(Item::open(&hidden, &got, hidden_at).is_err());
    }

    #[test]
    fn a_share_from_anyone_but_the_owner_is_refused() {
        let (owner, agent, key, _) = shared();
        let server = Identity::generate().unwrap();
        let forged = server.share(&key, &agent.public(), share()).unwrap();
        assert!(agent.accept(&forged, &owner.public(), share()).is_err());
    }

    #[test]
    fn another_agent_cannot_open_the_share() {
        let (owner, _, _, sealed) = shared();
        let other = Identity::generate().unwrap();
        assert!(other.accept(&sealed, &owner.public(), share()).is_err());
    }

    #[test]
    fn a_share_cannot_be_moved_to_another_member_or_item() {
        let (owner, agent, _, sealed) = shared();
        let other = Uuid::from_u128(9);
        for wrong in [
            Share {
                from: other,
                ..share()
            },
            Share {
                to: other,
                ..share()
            },
            Share {
                item: other,
                ..share()
            },
        ] {
            assert!(
                agent.accept(&sealed, &owner.public(), wrong).is_err(),
                "{wrong:?}"
            );
        }
    }

    #[test]
    fn every_changed_or_missing_byte_is_refused() {
        let (owner, agent, _, sealed) = shared();
        for i in 0..sealed.len() {
            let mut bad = sealed.clone();
            bad[i] ^= 1;
            assert!(
                agent.accept(&bad, &owner.public(), share()).is_err(),
                "byte {i}"
            );
            assert!(
                agent
                    .accept(&sealed[..i], &owner.public(), share())
                    .is_err(),
                "length {i}"
            );
        }
    }

    #[test]
    fn a_worthless_public_key_is_an_error_not_a_crash() {
        let (owner, _, key, _) = shared();
        assert!(owner.share(&key, &PublicKey([0; 32]), share()).is_err());
    }

    #[test]
    fn an_identity_survives_storage() {
        let account = Uuid::new_v4();
        let vault = VaultKey::generate().unwrap();
        let identity = Identity::generate().unwrap();
        let wrapped = identity.wrap(&vault, account).unwrap();
        let back = Identity::unwrap(&wrapped, &vault, account).unwrap();
        assert_eq!(back.public(), identity.public());
        assert!(Identity::unwrap(&wrapped, &vault, Uuid::new_v4()).is_err());
        assert_eq!(identity.public().fingerprint().len(), 23);
    }
}
