//! Loopback boundary checks and an optional cross-repository test.
use super::{Failure, Service};
use reqwest::header::{COOKIE, LOCATION, ORIGIN, SET_COOKIE};

#[test]
#[ignore = "requires ANITRACK_TRIAL_PORT from the website's local sample server"]
fn sample_handoff() {
    let port = std::env::var("ANITRACK_TRIAL_PORT")
        .unwrap()
        .parse()
        .unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let service = Service::new(port).unwrap();
            for manual in [false, true] {
                let Ok((a, listener)) = service.start().await else {
                    panic!("start failed")
                };
                let receiver = service.clone();
                let pending = a.clone();
                let callback =
                    tokio::spawn(async move { receiver.receive_callback(listener, pending).await });
                let mut url = service.begin(&a);
                let mut cookie = String::new();
                let mut choice =
                    ["continue", "7", if manual { "manual" } else { "open" }].into_iter();
                let mut form = None;
                let mut code = String::new();
                let mut matched = false;
                for _ in 0..10 {
                    let request = match form.take() {
                        Some(fields) => service
                            .http
                            .post(&url)
                            .header(ORIGIN, &service.origin)
                            .form(&fields),
                        None => service.http.get(&url),
                    };
                    let request = if url.starts_with(&service.url("browser/")) {
                        request.header(COOKIE, &cookie)
                    } else {
                        request
                    };
                    let Ok(response) = request.send().await else {
                        panic!("sample server unavailable")
                    };
                    if let Some(value) = response.headers().get(SET_COOKIE) {
                        cookie = value.to_str().unwrap().split(';').next().unwrap().into();
                    }
                    if response.status().is_redirection() {
                        let path = response.headers()[LOCATION].to_str().unwrap();
                        if path.starts_with('/') && !path.starts_with("//") {
                            url = format!("{}{path}", service.origin);
                        } else {
                            assert!(
                                path.starts_with("http://127.0.0.1:49187/api/signin/callback?")
                                    || path == service.url("browser/confirm")
                            );
                            url = path.into();
                        }
                        continue;
                    }
                    assert!(
                        response.status().is_success(),
                        "unexpected response {} at {}",
                        response.status(),
                        response.url().path()
                    );
                    let Ok(html) = response.text().await else {
                        panic!("invalid sample page")
                    };
                    if let Some(value) = choice.next() {
                        if value == "open" || value == "manual" {
                            matched = html.contains(&format!("<output>{}</output>", a.number));
                            assert!(matched);
                        }
                        let action = html
                            .split_once("<form action=\"")
                            .unwrap()
                            .1
                            .split('"')
                            .next()
                            .unwrap();
                        assert!(matches!(
                            action,
                            "/api/signin/browser/begin"
                                | "/api/signin/browser/confirm"
                                | "/sample/authorize"
                        ));
                        url = format!("{}{action}", service.origin);
                        let csrf = html
                            .split_once("name=\"csrf\" value=\"")
                            .unwrap()
                            .1
                            .split('"')
                            .next()
                            .unwrap();
                        form = Some([("choice", value.to_owned()), ("csrf", csrf.to_owned())]);
                    } else {
                        if manual {
                            code = html
                                .split_once("<output>")
                                .unwrap()
                                .1
                                .split('<')
                                .next()
                                .unwrap()
                                .into();
                            assert_eq!(code.len(), 8);
                        } else {
                            assert!(html.contains("dev.4ndrs.anitrack.trial:/signin"));
                        }
                        break;
                    }
                }
                assert!(matched);
                assert!(callback.await.unwrap().is_ok());
                let Ok(profile) = service.redeem(a.clone(), code, Some(7)).await else {
                    panic!("verification failed")
                };
                assert_eq!(profile.name.as_deref(), Some("Evening Post"));
                assert!(matches!(
                    service.redeem(a, String::new(), None).await,
                    Err(Failure::Expired)
                ));
            }
            let Ok((a, listener)) = service.start().await else {
                panic!("start failed")
            };
            drop(listener);
            service.cancel(a.clone()).await;
            assert!(matches!(
                service.redeem(a, String::new(), None).await,
                Err(Failure::Expired)
            ));
        });
}

#[test]
fn malformed_callbacks_leave_the_desktop_listener_available_until_canceled() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let service = Service::new(0).unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let mut a = super::sample_attempt();
            a.state = "expected".into();
            let receiver = service.clone();
            let pending = a.clone();
            let callback =
                tokio::spawn(async move { receiver.receive_callback(listener, pending).await });
            // A spurious local request must neither consume nor redirect the pending login.
            let base = format!("http://{address}/api/signin/callback");
            let good = format!("{base}?state={}&code=sample", a.state);
            for req in [
                service.http.get(format!("{base}?state=wrong&code=sample")),
                service.http.get(format!("{good}&state={}", a.state)),
                service.http.get(format!("{good}&error=access_denied")),
                service.http.get(&good).header("host", "example.invalid"),
                service.http.post(&good),
                service.http.get(&good).header("content-length", "1"),
            ] {
                let Ok(response) = req.send().await else {
                    panic!("listener unavailable")
                };
                assert_eq!(response.status(), 400);
                assert!(response.headers().get(LOCATION).is_none());
                assert_eq!(response.headers()["cache-control"], "no-store");
            }

            assert!(!callback.is_finished());
            callback.abort();
            assert!(callback.await.is_err());
            assert!(tokio::net::TcpListener::bind(address).await.is_ok());
        });
}
