//! The cryptography of Web Push: what is sent is encrypted for the browser (RFC 8291,
//! the `aes128gcm` coding of RFC 8188) and each request is signed with the daemon's key
//! (VAPID, RFC 8292). The primitives are RustCrypto's; here is only their order.

use aes_gcm::aead::{Aead as _, KeyInit as _};
use aes_gcm::{Aes128Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint as _;
use p256::{PublicKey, SecretKey};
use serde_json::json;
use sha2::Sha256;

const SALT_LEN: usize = 16;
const PUBLIC_KEY_LEN: usize = 65;
const AUTH_LEN: usize = 16;
/// Push services take no body over 4096 bytes, so there is one record.
const RECORD_LEN: usize = 4096;
/// The salt, the record's length, the length of the sender's key and the key.
const HEADER_LEN: usize = SALT_LEN + 4 + 1 + PUBLIC_KEY_LEN;
/// What fits beside the header, the delimiter and the tag of AES-GCM.
pub(super) const MAX_PLAINTEXT: usize = RECORD_LEN - HEADER_LEN - 1 - 16;

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the system has a source of randomness");
    bytes
}

fn random_key() -> SecretKey {
    loop {
        // Not every 32 bytes are a key, though nearly all are.
        if let Ok(key) = SecretKey::from_slice(&random::<32>()) {
            return key;
        }
    }
}

fn uncompressed(key: &PublicKey) -> [u8; PUBLIC_KEY_LEN] {
    let point = key.to_encoded_point(false);
    point.as_bytes().try_into().expect("an uncompressed P-256 point is 65 bytes")
}

/// Browsers write these without padding, some libraries with it.
fn decode(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

/// The browser's side of a subscription: what only it can read is encrypted with these.
#[derive(Clone)]
pub(super) struct Recipient {
    key: PublicKey,
    auth: [u8; AUTH_LEN],
}

impl Recipient {
    pub(super) fn parse(p256dh: &str, auth: &str) -> Result<Self, String> {
        let key = decode(p256dh)
            .filter(|bytes| bytes.len() == PUBLIC_KEY_LEN)
            .and_then(|bytes| PublicKey::from_sec1_bytes(&bytes).ok())
            .ok_or("p256dh is not a P-256 public key")?;
        let auth = decode(auth)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or("auth is not a secret of 16 bytes")?;
        Ok(Self { key, auth })
    }

    /// The body of a push request. `plaintext` is at most [`MAX_PLAINTEXT`] long.
    pub(super) fn encrypt(&self, plaintext: &[u8]) -> Vec<u8> {
        self.encrypt_with(plaintext, &random_key(), random())
    }

    fn encrypt_with(&self, plaintext: &[u8], sender: &SecretKey, salt: [u8; SALT_LEN]) -> Vec<u8> {
        debug_assert!(plaintext.len() <= MAX_PLAINTEXT);
        let sender_key = uncompressed(&sender.public_key());
        let shared = p256::ecdh::diffie_hellman(sender.to_nonzero_scalar(), self.key.as_affine());
        let expand = |hkdf: &Hkdf<Sha256>, info: &[&[u8]], out: &mut [u8]| {
            hkdf.expand_multi_info(info, out).expect("HKDF gives this many bytes");
        };

        let mut input = [0u8; 32];
        let hkdf = Hkdf::<Sha256>::new(Some(&self.auth), shared.raw_secret_bytes());
        expand(&hkdf, &[b"WebPush: info\0", &uncompressed(&self.key), &sender_key], &mut input);

        let hkdf = Hkdf::<Sha256>::new(Some(&salt), &input);
        let (mut key, mut nonce) = ([0u8; 16], [0u8; 12]);
        expand(&hkdf, &[b"Content-Encoding: aes128gcm\0"], &mut key);
        expand(&hkdf, &[b"Content-Encoding: nonce\0"], &mut nonce);

        // 2 marks the last record.
        let record = [plaintext, &[2]].concat();
        let sealed = Aes128Gcm::new(&key.into())
            .encrypt(Nonce::from_slice(&nonce), record.as_slice())
            .expect("AES-GCM takes a record this short");

        let mut body = Vec::with_capacity(HEADER_LEN + sealed.len());
        body.extend_from_slice(&salt);
        body.extend_from_slice(&(RECORD_LEN as u32).to_be_bytes());
        body.push(PUBLIC_KEY_LEN as u8);
        body.extend_from_slice(&sender_key);
        body.extend_from_slice(&sealed);
        body
    }
}

/// The key the daemon signs its requests with. A browser's subscription is bound to it.
pub(super) struct VapidKey {
    signing: SigningKey,
    public: String,
}

impl VapidKey {
    pub(super) fn generate() -> Self {
        Self::new(&random_key())
    }

    fn new(key: &SecretKey) -> Self {
        let public = URL_SAFE_NO_PAD.encode(uncompressed(&key.public_key()));
        Self { signing: SigningKey::from(key), public }
    }

    pub(super) fn parse(stored: &str) -> Option<Self> {
        SecretKey::from_slice(&decode(stored)?).ok().map(|key| Self::new(&key))
    }

    /// The private key, for the file it is kept in and nothing else.
    pub(super) fn to_stored(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.signing.to_bytes())
    }

    pub(super) fn public(&self) -> &str {
        &self.public
    }

    /// The `Authorization` of a request to the push service at `audience` (its origin),
    /// good until `expires` (seconds since the Unix epoch), at most a day ahead.
    /// `contact` is whom the service may write to about the sender.
    pub(super) fn authorization(&self, audience: &str, expires: u64, contact: &str) -> String {
        let part = |value: serde_json::Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let header = part(json!({ "typ": "JWT", "alg": "ES256" }));
        let claims = part(json!({ "aud": audience, "exp": expires, "sub": contact }));
        let signed = format!("{header}.{claims}");
        let signature: Signature = self.signing.sign(signed.as_bytes());
        let signature = URL_SAFE_NO_PAD.encode(signature.to_bytes());
        format!("vapid t={signed}.{signature}, k={}", self.public)
    }
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::VerifyingKey;
    use p256::ecdsa::signature::Verifier as _;

    use super::*;

    // RFC 8291, appendix A.
    const RECEIVER: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
    const SENDER_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
    const SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
    const PLAINTEXT: &str = "When I grow up, I want to be a watermelon";
    const BODY: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

    #[test]
    fn the_example_of_rfc_8291_comes_out_as_printed() {
        let recipient = Recipient::parse(RECEIVER, AUTH).unwrap();
        let sender = SecretKey::from_slice(&decode(SENDER_PRIVATE).unwrap()).unwrap();
        let salt = decode(SALT).unwrap().try_into().unwrap();
        let body = recipient.encrypt_with(PLAINTEXT.as_bytes(), &sender, salt);
        assert_eq!(URL_SAFE_NO_PAD.encode(body), BODY);
    }

    #[test]
    fn every_message_has_its_own_key_and_salt_and_the_longest_fits() {
        let recipient = Recipient::parse(RECEIVER, AUTH).unwrap();
        let (one, other) = (recipient.encrypt(b"same"), recipient.encrypt(b"same"));
        assert_ne!(one[..SALT_LEN], other[..SALT_LEN]);
        assert_ne!(one[SALT_LEN + 5..HEADER_LEN], other[SALT_LEN + 5..HEADER_LEN]);
        assert_eq!(recipient.encrypt(&[b'x'; MAX_PLAINTEXT]).len(), RECORD_LEN);
    }

    #[test]
    fn keys_that_are_not_a_browsers_are_refused() {
        assert!(Recipient::parse(&format!("{RECEIVER}="), &format!("{AUTH}==")).is_ok());
        let mut off_the_curve = decode(RECEIVER).unwrap();
        off_the_curve[64] ^= 1;
        for (p256dh, auth) in [
            ("", AUTH),
            ("not base64!", AUTH),
            (&RECEIVER[..40], AUTH),
            (&URL_SAFE_NO_PAD.encode(off_the_curve), AUTH),
            (RECEIVER, ""),
            (RECEIVER, "AAAA"),
        ] {
            assert!(Recipient::parse(p256dh, auth).is_err(), "{p256dh} {auth}");
        }
    }

    #[test]
    fn a_request_is_signed_with_the_key_browsers_are_given() {
        let key = VapidKey::generate();
        let key = VapidKey::parse(&key.to_stored()).unwrap();
        let header =
            key.authorization("https://push.example", 1_700_000_000, "https://qcc.example");
        let (token, public) = header.strip_prefix("vapid t=").unwrap().split_once(", k=").unwrap();
        assert_eq!(public, key.public());

        let (signed, signature) = token.rsplit_once('.').unwrap();
        let verifying = VerifyingKey::from_sec1_bytes(&decode(public).unwrap()).unwrap();
        let signature = Signature::from_slice(&decode(signature).unwrap()).unwrap();
        verifying.verify(signed.as_bytes(), &signature).unwrap();

        let (header, claims) = signed.split_once('.').unwrap();
        let read =
            |part| -> serde_json::Value { serde_json::from_slice(&decode(part).unwrap()).unwrap() };
        assert_eq!(read(header), json!({ "typ": "JWT", "alg": "ES256" }));
        assert_eq!(
            read(claims),
            json!({ "aud": "https://push.example", "exp": 1_700_000_000u64, "sub": "https://qcc.example" })
        );
    }
}
