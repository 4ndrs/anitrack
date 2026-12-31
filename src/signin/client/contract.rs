//! Sample server checks and an optional cross-repository test.
use super::{Attempt, B64, Failure, LIFETIME, Service, now};
use base64::Engine;
use crypto_box::{PublicKey, SecretKey, aead::OsRng};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};

#[cfg(feature = "signin-trial")]
#[test]
#[ignore = "requires ANITRACK_TRIAL_PORT and ANITRACK_TRIAL_DRIVER"]
fn sample_browser_signin() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let port = std::env::var("ANITRACK_TRIAL_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let driver = std::env::var_os("ANITRACK_TRIAL_DRIVER").unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let service = Service::trial(port).unwrap();
            let mut attempt = service.start().await.unwrap();
            let mut browser = Command::new("node")
                .arg(driver)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            writeln!(browser.stdin.take().unwrap(), "{}", service.begin(&attempt)).unwrap();
            let output = browser.wait_with_output().unwrap();
            assert!(output.status.success(), "sample browser failed");
            let Ok(reply) = std::str::from_utf8(&output.stdout) else {
                panic!("invalid browser output")
            };
            let token = attempt.accept(reply.trim_end()).unwrap();
            assert!(attempt.accept(reply.trim_end()).is_err());
            let profile = service.verify_trial(token, Some(7)).await.unwrap();
            assert_eq!(profile.id, Some(7));
            assert_eq!(profile.name.as_deref(), Some("Evening Post"));
        });
}

#[test]
fn start_sends_public_key_and_opens_ticket_in_fragment() {
    use std::io::{BufRead, BufReader, Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let signing_key = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let fixture = std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        let mut reader = BufReader::new(&socket);
        let mut lines = reader.by_ref().lines().map(Result::unwrap);
        assert_eq!(lines.next().unwrap(), "POST /api/signin/start HTTP/1.1");
        let mut size = 0;
        for line in lines.take_while(|line| !line.is_empty()) {
            if let Some(len) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
                size = len.parse().unwrap();
            }
        }
        let mut body = vec![0; size];
        reader.read_exact(&mut body).unwrap();
        let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(request.as_object().unwrap().len(), 2);
        for field in ["id", "key"] {
            assert_eq!(
                B64.decode(request[field].as_str().unwrap()).unwrap().len(),
                32
            );
        }
        let reply =
            serde_json::json!({"ticket":"abc-def","number":"012345","signingKey":signing_key});
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{reply}"
        )
        .unwrap();
    });
    let service = Service::trial(address.port()).unwrap();
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(service.start());
    let Ok(attempt) = result else {
        panic!("start failed")
    };
    fixture.join().unwrap();
    assert_eq!(attempt.number, "012345");
    assert_eq!(
        service.begin(&attempt),
        format!("http://{address}/api/signin/browser/begin#abc-def")
    );
}

fn random_signer() -> Ed25519KeyPair {
    let key = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(key.as_ref()).unwrap()
}

fn sample() -> (Attempt, Ed25519KeyPair, PublicKey, Value) {
    let signer = random_signer();
    let secret = SecretKey::generate(&mut OsRng);
    let public = secret.public_key();
    let attempt = Attempt {
        deadline: std::time::Instant::now() + LIFETIME,
        expires: now() + LIFETIME.as_secs(),
        number: "123456".into(),
        id: B64.encode([1; 32]),
        ticket: String::new(),
        issuer: "anitrack-trial",
        secret: Some(secret),
        signing_key: signer.public_key().as_ref().try_into().unwrap(),
    };
    let grant = json!({
        "iss": "anitrack-trial", "aud": "anitrack-desktop", "id": attempt.id,
        "key": B64.encode(&public), "exp": now() + 60, "token": "x".repeat(1100)
    });
    (attempt, signer, public, grant)
}

fn seal(signer: &Ed25519KeyPair, recipient: &PublicKey, grant: &Value) -> String {
    let message = serde_json::to_vec(grant).unwrap();
    let signed = [signer.sign(&message).as_ref(), &message].concat();
    B64.encode(recipient.seal(&mut OsRng, &signed).unwrap())
}

pub(in crate::signin) fn sample_attempt() -> (Attempt, String) {
    let (attempt, signer, recipient, grant) = sample();
    (attempt, seal(&signer, &recipient, &grant))
}

#[test]
fn rejects_bad_replies_without_consuming_the_valid_one() {
    let (mut attempt, signer, recipient, grant) = sample();
    let valid = seal(&signer, &recipient, &grant);
    let other = random_signer();
    for invalid in [
        String::new(),
        "not a response".into(),
        "x".repeat(32_769),
        B64.encode([0; 33]),
        valid[..valid.len() - 1].to_owned(),
        B64.encode(recipient.seal(&mut OsRng, b"short").unwrap()),
        seal(&other, &recipient, &grant),
        seal(
            &signer,
            &SecretKey::generate(&mut OsRng).public_key(),
            &grant,
        ),
    ] {
        assert!(matches!(attempt.accept(&invalid), Err(Failure::Invalid)));
    }
    for (field, invalid) in [
        ("iss", json!("other")),
        ("aud", json!("other")),
        ("id", json!(B64.encode([2; 32]))),
        ("key", json!(B64.encode([3; 32]))),
        ("exp", json!(now() + 90)),
        ("token", json!("")),
    ] {
        let mut bad = grant.clone();
        bad[field] = invalid;
        assert!(
            matches!(
                attempt.accept(&seal(&signer, &recipient, &bad)),
                Err(Failure::Invalid)
            ),
            "{field}"
        );
    }
    let mut stale = grant;
    stale["exp"] = json!(now());
    assert!(matches!(
        attempt.accept(&seal(&signer, &recipient, &stale)),
        Err(Failure::Stale)
    ));
    assert_eq!(attempt.accept(&valid).unwrap().len(), 1100);
    assert!(attempt.accept(&valid).is_err());
}

#[test]
fn a_new_or_expired_attempt_cannot_accept_an_old_reply() {
    let (mut first, reply) = sample_attempt();
    let (mut second, _) = sample_attempt();
    assert!(second.accept(&reply).is_err());
    first.deadline = std::time::Instant::now();
    assert!(matches!(first.accept(&reply), Err(Failure::Expired)));
}

#[test]
fn desktop_requires_the_pinned_signer_and_live_issuer() {
    let (mut attempt, signer, public, mut grant) = sample();
    let pin = attempt.signing_key;
    let service = Service::live(pin).unwrap();
    assert_eq!(
        service.begin(&attempt),
        "https://anitrack.4ndrs.dev/api/signin/browser/begin#"
    );
    assert!(
        service
            .signer(&B64.encode(random_signer().public_key().as_ref()))
            .is_err()
    );
    attempt.signing_key = service.signer(&B64.encode(pin)).unwrap();
    attempt.issuer = service.issuer();
    assert!(attempt.accept(&seal(&signer, &public, &grant)).is_err());
    grant["iss"] = json!("https://anitrack.4ndrs.dev");
    assert!(attempt.accept(&seal(&signer, &public, &grant)).is_ok());
}
