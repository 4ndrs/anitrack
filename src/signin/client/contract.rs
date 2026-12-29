//! Optional cross-repository test. Only use a fresh, local sample server.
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
                let Ok(a) = service.start().await else {
                    panic!("start failed")
                };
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
                    let Ok(response) = request.header(COOKIE, &cookie).send().await else {
                        panic!("sample server unavailable")
                    };
                    if let Some(value) = response.headers().get(SET_COOKIE) {
                        cookie = value.to_str().unwrap().split(';').next().unwrap().into();
                    }
                    if response.status().is_redirection() {
                        let path = response.headers()[LOCATION].to_str().unwrap();
                        assert!(path.starts_with('/') && !path.starts_with("//"));
                        url = format!("{}{path}", service.origin);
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
                            "/api/signin/begin" | "/api/signin/confirm" | "/sample/authorize"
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
                let Ok(profile) = service.redeem(a.clone(), code, Some(7)).await else {
                    panic!("verification failed")
                };
                assert_eq!(profile.name.as_deref(), Some("Evening Post"));
                assert!(matches!(
                    service.redeem(a, String::new(), None).await,
                    Err(Failure::Expired)
                ));
            }
            let Ok(a) = service.start().await else {
                panic!("start failed")
            };
            service.cancel(a.clone()).await;
            assert!(matches!(
                service.redeem(a, String::new(), None).await,
                Err(Failure::Expired)
            ));
        });
}
