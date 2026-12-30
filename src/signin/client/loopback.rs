//! The browser returns only to the loopback socket opened for this attempt.
//! Never reflect the request target, even on failure.
use super::{Attempt, Failure, Service};
use serde_json::json;
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{timeout, timeout_at},
};

pub(super) const ADDRESS: &str = "127.0.0.1:49187";
const IO_LIMIT: Duration = Duration::from_secs(2);

enum Outcome {
    Approved(String),
    Denied,
}

async fn read_callback(socket: &mut TcpStream, host: &str, state: &str) -> Option<Outcome> {
    let mut buffer = vec![0; 16384];
    let mut used = 0;
    loop {
        let n = socket.read(&mut buffer[used..]).await.ok()?;
        if n == 0 {
            return None;
        }
        let start = used.saturating_sub(3);
        used += n;
        if buffer[start..used].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut headers);
    if request.parse(&buffer[..used]).ok()? != httparse::Status::Complete(used)
        || request.method != Some("GET")
        || request.version != Some(1)
    {
        return None;
    }
    if request.headers.iter().any(|h| {
        h.name.eq_ignore_ascii_case("transfer-encoding")
            || (h.name.eq_ignore_ascii_case("content-length") && h.value != b"0")
    }) {
        return None;
    }
    let mut hosts = request
        .headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("host"));
    if hosts.next()?.value != host.as_bytes() || hosts.next().is_some() {
        return None;
    }
    let query = request.path?.strip_prefix("/api/signin/callback?")?;
    let url = reqwest::Url::parse(&format!("http://{ADDRESS}/?{query}")).ok()?;
    if url.fragment().is_some() {
        return None;
    }
    let mut matched = false;
    let mut outcome = None;
    for (name, value) in url.query_pairs() {
        match name.as_ref() {
            "state" if !matched && value == state => matched = true,
            "code" if outcome.is_none() && !value.is_empty() && value.len() <= 4096 => {
                outcome = Some(Outcome::Approved(value.into_owned()));
            }
            "error" if outcome.is_none() && value == "access_denied" => {
                outcome = Some(Outcome::Denied)
            }
            _ => return None,
        }
    }
    if matched { outcome } else { None }
}

async fn respond(socket: &mut TcpStream, location: Option<String>) {
    let status = match location {
        Some(url) => format!("303 See Other\r\nLocation: {url}"),
        None => "400 Bad Request".into(),
    };
    let reply = format!(
        "HTTP/1.1 {status}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = timeout(IO_LIMIT, socket.write_all(reply.as_bytes())).await;
}

impl Service {
    pub async fn receive_callback(&self, listener: TcpListener, a: Attempt) -> Result<(), Failure> {
        let host = listener
            .local_addr()
            .map_err(|_| Failure::Unavailable)?
            .to_string();
        timeout_at(a.deadline.into(), async {
            loop {
                let (mut socket, _) = listener.accept().await.map_err(|_| Failure::Unavailable)?;
                let Ok(Some(outcome)) =
                    timeout(IO_LIMIT, read_callback(&mut socket, &host, &a.state)).await
                else {
                    respond(&mut socket, None).await;
                    continue;
                };
                // One matching response per listener. No configurable redirect destinations.
                drop(listener);
                let mut body = json!({"id":a.id,"state":a.state,"verifier":a.verifier});
                let (route, result) = match outcome {
                    Outcome::Approved(code) => {
                        body["code"] = code.into();
                        ("browser/confirm", Ok(()))
                    }
                    Outcome::Denied => {
                        body["error"] = "access_denied".into();
                        ("denied", Err(Failure::Expired))
                    }
                };
                let handoff = self.http.post(self.url("handoff")).json(&body).send().await;
                if !matches!(&handoff, Ok(r) if r.status() == reqwest::StatusCode::NO_CONTENT) {
                    respond(&mut socket, None).await;
                    return Err(if handoff.is_err() {
                        Failure::Unavailable
                    } else {
                        Failure::Expired
                    });
                }
                respond(&mut socket, Some(self.url(route))).await;
                return result;
            }
        })
        .await
        .map_err(|_| Failure::Expired)?
    }
}
