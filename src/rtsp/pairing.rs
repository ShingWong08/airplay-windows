//! Pairing and the FairPlay handshake: pair-setup swaps long-term keys, pair-verify agrees
//! a session secret, fp-setup unlocks the key the mirror stream is encrypted with.

use ctr::cipher::{KeyIvInit, StreamCipher};
use ed25519_dalek::{Signature, Signer, Verifier, VerifyingKey};
use sha2::{Digest, Sha512};
use x25519_dalek::{PublicKey, StaticSecret};

use super::message::Reply;
use super::{Aes128Ctr, Session};
use crate::Result;
use crate::receiver::randomBytes;

/// The keys agreed in pair-verify.
pub struct Pairing {
    pub sharedSecret: [u8; 32],
    ourPublic: [u8; 32],
    theirPublic: [u8; 32],
    theirKey: VerifyingKey,
    // Continues after encrypting our signature; step 2 decrypts the iPad's with it.
    cipher: Aes128Ctr,
}

impl Session {
    /// POST /pair-setup: swap long-term Ed25519 public keys (no PIN).
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - body (&[u8]): The iPad's 32-byte public key.
    /// Errors:
    ///     Any other body means the iPad wants PIN pairing, which this tool does not do.
    pub(super) fn pairSetup(&self, body: &[u8]) -> Result<Reply> {
        if body.len() != 32 {
            return Err(
                "The iPad asked for PIN pairing, which this receiver does not support".into(),
            );
        }

        Ok(Reply::binary(
            self.receiver.signingKey.verifying_key().to_bytes().to_vec(),
        ))
    }

    /// POST /pair-verify: agree an X25519 secret and prove both sides hold their keys.
    ///
    /// Step 1 (first byte 1) carries the iPad's X25519 and Ed25519 public keys; we answer
    /// with our X25519 key and our signature, AES-CTR encrypted with the new secret.
    /// Step 2 (first byte 0) carries the iPad's encrypted signature; the same CTR stream
    /// continues to decrypt it.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - body (&[u8]): 4 flag bytes and 64 bytes of keys or signature.
    /// Errors:
    ///     A malformed body, step 2 before step 1, or a signature that does not verify.
    pub(super) fn pairVerify(&mut self, body: &[u8]) -> Result<Reply> {
        match body {
            [1, _, _, _, keys @ ..] if keys.len() == 64 => {
                let theirPublic: [u8; 32] = keys[..32].try_into()?;
                let theirKey = VerifyingKey::from_bytes(keys[32..].try_into()?)?;
                let secret = StaticSecret::from(randomBytes::<32>()?);
                let ourPublic = PublicKey::from(&secret).to_bytes();
                let sharedSecret = secret
                    .diffie_hellman(&PublicKey::from(theirPublic))
                    .to_bytes();
                let mut cipher = Aes128Ctr::new(
                    &sha512Prefix(&[b"Pair-Verify-AES-Key", &sharedSecret]).into(),
                    &sha512Prefix(&[b"Pair-Verify-AES-IV", &sharedSecret]).into(),
                );
                let mut signature = self
                    .receiver
                    .signingKey
                    .sign(&[ourPublic, theirPublic].concat())
                    .to_bytes();
                cipher.apply_keystream(&mut signature);
                self.pairing = Some(Pairing {
                    sharedSecret,
                    ourPublic,
                    theirPublic,
                    theirKey,
                    cipher,
                });

                Ok(Reply::binary([ourPublic.as_slice(), &signature].concat()))
            }
            [0, _, _, _, encrypted @ ..] if encrypted.len() == 64 => {
                let pairing = self
                    .pairing
                    .as_mut()
                    .ok_or("pair-verify step 2 came before step 1")?;
                let mut signature: [u8; 64] = encrypted.try_into()?;
                pairing.cipher.apply_keystream(&mut signature);
                pairing
                    .theirKey
                    .verify(
                        &[pairing.theirPublic, pairing.ourPublic].concat(),
                        &Signature::from_bytes(&signature),
                    )
                    .map_err(|_| "The iPad's pairing signature does not verify")?;

                Ok(Reply::empty())
            }
            _ => Err(format!("Malformed pair-verify body ({} bytes)", body.len()).into()),
        }
    }

    /// POST /fp-setup: the two FairPlay handshake messages.
    ///
    /// Parameters:
    ///     Mandatory:
    ///         - body (&[u8]): 16 bytes (mode selection) or 164 bytes (key message).
    /// Errors:
    ///     Another length, or a FairPlay version or mode this code does not know.
    pub(super) fn fairPlaySetup(&mut self, body: &[u8]) -> Result<Reply> {
        let reply = match body.len() {
            16 => self.fairPlay.setup(body.try_into()?)?.to_vec(),
            164 => self.fairPlay.handshake(body.try_into()?)?.to_vec(),
            length => return Err(format!("Unexpected fp-setup length {length}").into()),
        };

        Ok(Reply::binary(reply))
    }
}

/// The first 16 bytes of SHA-512 over the parts, how AirPlay derives every AES key.
///
/// Parameters:
///     Mandatory:
///         - parts (&[&[u8]]): Hashed in order, e.g. [b"Pair-Verify-AES-Key", secret].
/// Returns:
///     [u8; 16]: An AES-128 key or IV.
pub fn sha512Prefix(parts: &[&[u8]]) -> [u8; 16] {
    let mut hasher = Sha512::new();
    for eachPart in parts {
        hasher.update(eachPart);
    }
    let digest = hasher.finalize();
    let mut prefix = [0u8; 16];
    prefix.copy_from_slice(&digest[..16]);

    prefix
}

#[cfg(test)]
mod tests {
    use super::super::testSession;
    use super::*;
    use ed25519_dalek::SigningKey;

    /// Play the iPad's side of pair-verify and check both signatures.
    #[test]
    fn pairVerifyRoundTrip() {
        let mut session = testSession();
        let clientSigning = SigningKey::from_bytes(&[9; 32]);
        let clientSecret = StaticSecret::from([3; 32]);
        let clientPublic = PublicKey::from(&clientSecret).to_bytes();

        let stepOne = [
            [1, 0, 0, 0].as_slice(),
            &clientPublic,
            &clientSigning.verifying_key().to_bytes(),
        ]
        .concat();
        let reply = session.pairVerify(&stepOne).unwrap().body;
        assert_eq!(reply.len(), 96);
        let serverPublic: [u8; 32] = reply[..32].try_into().unwrap();
        let shared = clientSecret
            .diffie_hellman(&PublicKey::from(serverPublic))
            .to_bytes();
        let mut cipher = Aes128Ctr::new(
            &sha512Prefix(&[b"Pair-Verify-AES-Key", &shared]).into(),
            &sha512Prefix(&[b"Pair-Verify-AES-IV", &shared]).into(),
        );
        let mut serverSignature: [u8; 64] = reply[32..].try_into().unwrap();
        cipher.apply_keystream(&mut serverSignature);
        session
            .receiver
            .signingKey
            .verifying_key()
            .verify(
                &[serverPublic, clientPublic].concat(),
                &Signature::from_bytes(&serverSignature),
            )
            .unwrap();

        let mut clientSignature = clientSigning
            .sign(&[clientPublic, serverPublic].concat())
            .to_bytes();
        cipher.apply_keystream(&mut clientSignature);
        let stepTwo = [[0, 0, 0, 0].as_slice(), &clientSignature].concat();
        assert!(session.pairVerify(&stepTwo).is_ok());

        clientSignature[0] ^= 1;
        let forged = [[0, 0, 0, 0].as_slice(), &clientSignature].concat();
        assert!(session.pairVerify(&forged).is_err());
    }
}
