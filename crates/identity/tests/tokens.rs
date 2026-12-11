//! The crate's public interface: what an Issuer signs and what a Tool gets back when it checks.
use forge_identity::{
    Claims, KeyError, KeyId, Principal, PublicKey, Refusal, SecretKey, SignError, check, sign,
    untrusted_key_id,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PRINCIPAL: &str = "0b6e3a1c-4f2d-4c8b-9a7e-2d5f1e3c4b6a";

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

fn principal() -> Principal {
    PRINCIPAL.parse().expect("a UUIDv4")
}

#[test]
fn a_signed_token_checks_against_its_issuers_public_key() {
    let issuer = SecretKey::generate().expect("a key");
    let claims = Claims {
        principal: principal(),
        start: Some("s12".to_owned()),
        expires: None,
    };
    let token = sign(&issuer, &claims, at(1_800_000_000)).expect("a token");

    let checked = check(&token, &[issuer.public_key()], at(1_800_000_100)).expect("accepted");

    assert_eq!(checked.principal.to_string(), PRINCIPAL);
    assert_eq!(checked.start.as_deref(), Some("s12"));
    assert_eq!(checked.issued_at, Some(at(1_800_000_000)));
    assert_eq!(checked.expires, None);
    assert_eq!(checked.key_id, issuer.public_key().key_id());
    assert!(token.starts_with("v4.public."));
}

/// Signs any payload and footer as `v4.public` with an Issuer's key, as a careless or hostile
/// signer could.
fn raw(issuer: &SecretKey, payload: &str, footer: Option<&str>, assertion: &[u8]) -> String {
    use pasetors::{keys::AsymmetricSecretKey, version4::PublicToken};
    let key = AsymmetricSecretKey::try_from(issuer.to_paserk().as_str()).expect("a k4.secret");
    PublicToken::sign(
        &key,
        payload.as_bytes(),
        footer.map(str::as_bytes),
        Some(assertion),
    )
    .expect("a token")
}

/// Signs any payload as an Identity Token would be: the Issuer's key id in the footer, and the
/// purpose written out here rather than taken from the crate.
fn signed_as_identity(issuer: &SecretKey, payload: &str) -> String {
    raw(issuer, payload, Some(&footer(issuer)), b"forge-identity-v1")
}

fn footer(issuer: &SecretKey) -> String {
    format!(r#"{{"kid":"{}"}}"#, issuer.public_key().key_id())
}

fn payload() -> String {
    format!(r#"{{"sub":"{PRINCIPAL}","iat":"2027-01-15T08:00:00Z"}}"#)
}

fn refusal(token: &str, issuer: &SecretKey) -> Refusal {
    check(token, &[issuer.public_key()], at(1_800_000_000)).expect_err("refused")
}

#[test]
fn a_token_that_is_not_v4_public_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    let token = sign(&issuer, &claims(), at(1_800_000_000)).expect("a token");

    for other in [
        token.replacen("v4.public.", "v4.local.", 1),
        token.replacen("v4.public.", "v2.public.", 1),
        "v4.public.not-base64!".to_owned(),
        String::new(),
    ] {
        assert_eq!(refusal(&other, &issuer), Refusal::NotV4Public, "{other}");
    }
}

#[test]
fn a_token_without_a_key_id_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    for footer in [None, Some("{}"), Some(r#"{"kid":7}"#), Some("not json")] {
        let token = raw(&issuer, &payload(), footer, b"forge-identity-v1");
        assert_eq!(
            refusal(&token, &issuer),
            Refusal::KeyIdMissing,
            "{footer:?}"
        );
    }
}

#[test]
fn a_token_from_an_untrusted_issuer_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    let stranger = SecretKey::generate().expect("a key");
    let token = sign(&stranger, &claims(), at(1_800_000_000)).expect("a token");

    assert_eq!(refusal(&token, &issuer), Refusal::KeyIdUnknown);
    assert_eq!(
        check(&token, &[], at(1_800_000_000)),
        Err(Refusal::KeyIdUnknown)
    );
}

#[test]
fn a_token_whose_signature_fails_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    let stranger = SecretKey::generate().expect("a key");
    // Signed by a stranger, but naming the trusted Issuer's key id.
    let token = raw(
        &stranger,
        &payload(),
        Some(&footer(&issuer)),
        b"forge-identity-v1",
    );

    assert_eq!(refusal(&token, &issuer), Refusal::SignatureFails);
}

#[test]
fn a_token_signed_by_the_same_key_for_another_purpose_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    for assertion in [&b""[..], b"forge-identity-v2", b"some-other-tool"] {
        let token = raw(&issuer, &payload(), Some(&footer(&issuer)), assertion);
        assert_eq!(refusal(&token, &issuer), Refusal::SignatureFails);
    }
}

fn claims() -> Claims {
    Claims {
        principal: principal(),
        start: None,
        expires: None,
    }
}

#[test]
fn a_token_without_a_well_formed_principal_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    for payload in [
        r#"{"iat":"2027-01-15T08:00:00Z"}"#.to_owned(),
        r#"{"sub":7}"#.to_owned(),
        r#"{"sub":"reviewer"}"#.to_owned(),
        // Uppercase, and a version 1 UUID.
        format!(r#"{{"sub":"{}"}}"#, PRINCIPAL.to_uppercase()),
        r#"{"sub":"0b6e3a1c-4f2d-1c8b-9a7e-2d5f1e3c4b6a"}"#.to_owned(),
        // Not an object at all.
        format!(r#"["{PRINCIPAL}"]"#),
        "not json".to_owned(),
    ] {
        let token = signed_as_identity(&issuer, &payload);
        assert_eq!(
            refusal(&token, &issuer),
            Refusal::PrincipalMalformed,
            "{payload}"
        );
    }
}

#[test]
fn a_token_is_accepted_until_its_expiry_and_refused_from_then_on() {
    let issuer = SecretKey::generate().expect("a key");
    let claims = Claims {
        expires: Some(at(1_800_000_060)),
        ..claims()
    };
    let token = sign(&issuer, &claims, at(1_800_000_000)).expect("a token");
    let keys = [issuer.public_key()];

    let checked = check(&token, &keys, at(1_800_000_059)).expect("still accepted");
    assert_eq!(checked.expires, Some(at(1_800_000_060)));
    assert_eq!(
        check(&token, &keys, at(1_800_000_060)),
        Err(Refusal::Expired)
    );
    assert_eq!(
        check(&token, &keys, at(1_900_000_000)),
        Err(Refusal::Expired)
    );
}

#[test]
fn a_token_whose_known_claims_cannot_be_read_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    for times in [
        r#""exp":"tomorrow""#,
        r#""exp":1800000060"#,
        r#""exp":"2027-02-30T08:00:00Z""#,
        r#""exp":"2027-01-15T08:00:00+01:00""#,
        r#""iat":"2027-01-15""#,
        r#""start":12"#,
    ] {
        let payload = format!(r#"{{"sub":"{PRINCIPAL}",{times}}}"#);
        let token = signed_as_identity(&issuer, &payload);
        assert_eq!(refusal(&token, &issuer), Refusal::ClaimMalformed, "{times}");
    }
}

#[test]
fn claims_a_tool_does_not_know_are_ignored() {
    let issuer = SecretKey::generate().expect("a key");
    let payload = format!(
        r#"{{"sub":"{PRINCIPAL}","start":"s3","aud":"broker","place":{{"tab":"t1"}},"nbf":"later"}}"#
    );
    let token = signed_as_identity(&issuer, &payload);

    let checked = check(&token, &[issuer.public_key()], at(1_800_000_000)).expect("accepted");
    assert_eq!(checked.principal, principal());
    assert_eq!(checked.start.as_deref(), Some("s3"));
    assert_eq!(checked.issued_at, None);
}

#[test]
fn times_are_read_as_rfc_3339_in_utc() {
    let issuer = SecretKey::generate().expect("a key");
    // Worked out independently of the crate, leap day and century included.
    for (written, seconds) in [
        ("2027-01-15T08:00:00Z", 1_800_000_000),
        ("2027-01-15T08:00:00.750Z", 1_800_000_000),
        ("2000-02-29T00:00:00Z", 951_782_400),
        ("2100-03-01T00:00:00Z", 4_107_542_400),
    ] {
        let payload = format!(r#"{{"sub":"{PRINCIPAL}","iat":"{written}"}}"#);
        let token = signed_as_identity(&issuer, &payload);
        let checked = check(&token, &[issuer.public_key()], at(1)).expect("accepted");
        assert_eq!(checked.issued_at, Some(at(seconds)), "{written}");
    }
}

#[test]
fn keys_round_trip_as_paserk() {
    let issuer = SecretKey::generate().expect("a key");
    let secret = issuer.to_paserk();
    let public = issuer.public_key().to_string();
    let id = issuer.public_key().key_id().to_string();
    assert!(secret.starts_with("k4.secret."), "{secret}");
    assert!(public.starts_with("k4.public."), "{public}");
    assert!(id.starts_with("k4.pid."), "{id}");

    let read: SecretKey = secret.parse().expect("a k4.secret");
    assert_eq!(read.to_paserk(), secret);
    let trusted: PublicKey = public.parse().expect("a k4.public");
    assert_eq!(trusted.to_string(), public);
    assert_eq!(id.parse::<KeyId>().expect("a k4.pid"), trusted.key_id());

    // A key read back signs tokens that the original public key accepts.
    let token = sign(&read, &claims(), at(1_800_000_000)).expect("a token");
    assert!(check(&token, &[trusted], at(1_800_000_000)).is_ok());
}

#[test]
fn a_paserk_of_another_kind_is_refused() {
    let issuer = SecretKey::generate().expect("a key");
    let secret = issuer.to_paserk();
    let public = issuer.public_key().to_string();
    let id = issuer.public_key().key_id().to_string();

    assert_eq!(public.parse::<SecretKey>().err(), Some(KeyError::Malformed));
    assert_eq!(secret.parse::<PublicKey>().err(), Some(KeyError::Malformed));
    assert_eq!(public.parse::<KeyId>().err(), Some(KeyError::Malformed));
    assert_eq!(
        id.replacen("k4.pid.", "k4.sid.", 1).parse::<KeyId>().err(),
        Some(KeyError::Malformed)
    );
    assert_eq!(
        public.replacen("k4.", "k2.", 1).parse::<PublicKey>().err(),
        Some(KeyError::Malformed)
    );
    assert_eq!(
        "k4.public.short".parse::<PublicKey>().err(),
        Some(KeyError::Malformed)
    );
}

#[test]
fn a_secret_key_never_shows_itself_in_debug_output() {
    let issuer = SecretKey::generate().expect("a key");
    let shown = format!("{issuer:?}");
    let paserk = issuer.to_paserk();
    let encoded = paserk.trim_start_matches("k4.secret.");

    assert!(!shown.contains(encoded), "{shown}");
}

#[test]
fn a_time_that_cannot_be_written_is_not_signed() {
    let issuer = SecretKey::generate().expect("a key");
    let before_1970 = UNIX_EPOCH - Duration::from_secs(1);
    let after_9999 = at(253_402_300_800);

    assert_eq!(
        sign(&issuer, &claims(), before_1970),
        Err(SignError::TimeOutOfRange)
    );
    let claims = Claims {
        expires: Some(after_9999),
        ..claims()
    };
    assert_eq!(
        sign(&issuer, &claims, at(1)),
        Err(SignError::TimeOutOfRange)
    );
}

#[test]
fn a_refused_tokens_key_id_can_be_read_for_the_log_without_trusting_it() {
    let issuer = SecretKey::generate().expect("a key");
    let stranger = SecretKey::generate().expect("a key");
    let token = sign(&stranger, &claims(), at(1_800_000_000)).expect("a token");
    assert_eq!(refusal(&token, &issuer), Refusal::KeyIdUnknown);

    let expected = stranger.public_key().key_id().to_string();
    assert_eq!(untrusted_key_id(&token).as_deref(), Some(expected.as_str()));
    assert_eq!(untrusted_key_id("not a token"), None);
    let without = raw(&issuer, &payload(), None, b"forge-identity-v1");
    assert_eq!(untrusted_key_id(&without), None);
}
