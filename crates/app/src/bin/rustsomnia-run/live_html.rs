use super::batch::{Frame, Report, Session};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request, Response,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use ring::digest::{SHA256, digest};
use serde::Deserialize;
use std::{convert::Infallible, io::Write, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::Mutex,
    time::{Instant, timeout, timeout_at},
};
use uuid::Uuid;

const PAGE: &str = include_str!("live_html.html");
const SCRIPT: &str = include_str!("live_html.js");
const IDLE: Duration = Duration::from_secs(900);
const FAILED: &str = "Interactive HTML report stopped";
type Reply = Response<Full<Bytes>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    index: usize,
    #[serde(default)]
    id: Option<u32>,
    #[serde(default)]
    value: String,
    #[serde(default)]
    close: bool,
}

struct Live {
    report: Report,
    current: Option<(usize, Session)>,
    until: Instant,
    done: bool,
}

impl Live {
    async fn dispatch(&mut self, event: Event) -> Result<Vec<u8>, &'static str> {
        if event.close {
            self.done = true;
            return Ok(b"{}".to_vec());
        }
        let (number, html) = self.report.visualizations.get(event.index).ok_or(FAILED)?;
        let frame = if let Some(id) = event.id {
            let (index, session) = self.current.as_mut().ok_or(FAILED)?;
            if *index != event.index {
                return Err(FAILED);
            }
            session.dispatch(id, &event.value).await?
        } else {
            self.current = None;
            if let Some(input) = self
                .report
                .interactive
                .get(number)
                .filter(|s| !super::batch::needs_web(s))
            {
                let (session, frame) = Session::start(input).await?;
                self.current = Some((event.index, session));
                frame
            } else {
                Frame {
                    html: html.clone(),
                    controls: vec![],
                }
            }
        };
        self.until = Instant::now() + IDLE;
        serde_json::to_vec(&serde_json::json!({"number":number,"total":self.report.visualizations.len(),"frame":frame})).map_err(|_|FAILED)
    }
}

fn reply(status: u16, mime: &str, data: impl Into<Bytes>) -> Reply {
    let hash = STANDARD.encode(digest(&SHA256, SCRIPT.replace("\r\n", "\n").as_bytes()));
    Response::builder().status(status)
        .header("Content-Type",mime)
        .header("Cache-Control","no-store")
        .header("X-Content-Type-Options","nosniff")
        .header("Referrer-Policy","no-referrer")
        .header("Cross-Origin-Resource-Policy","same-origin")
        .header("Content-Security-Policy",format!("default-src 'none'; script-src 'sha256-{hash}'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"))
        .body(Full::new(data.into())).expect("fixed report headers")
}

struct Access {
    host: String,
    key: String,
    state: Mutex<Live>,
}

impl Access {
    async fn handle(&self, req: Request<Incoming>) -> Reply {
        let denied = || reply(403, "text/plain", "Unavailable");
        let matches = |name: &str, value: &str| {
            let mut fields = req.headers().get_all(name).iter();
            fields
                .next()
                .is_some_and(|s| s.as_bytes() == value.as_bytes())
                && fields.next().is_none()
        };
        if !matches("host", &self.host)
            || req.uri().path_and_query().is_none_or(|p| p.as_str() != "/")
        {
            return denied();
        }
        // The capability is in the fragment. The initial page has no report data.
        if req.method() == Method::GET {
            return reply(
                200,
                "text/html; charset=utf-8",
                PAGE.replace("/*client*/", SCRIPT),
            );
        }
        if req.method() != Method::POST
            || !matches("origin", &format!("http://{}", self.host))
            || !matches("x-rustsomnia", &self.key)
            || !matches("content-type", "application/json")
        {
            return denied();
        }
        let Ok(body) = Limited::new(req.into_body(), 32 * 1024).collect().await else {
            return denied();
        };
        let Ok(event) = serde_json::from_slice::<Event>(&body.to_bytes()) else {
            return denied();
        };
        let mut state = self.state.lock().await;
        match state.dispatch(event).await {
            Ok(data) => reply(200, "application/json", data),
            Err(_) => {
                state.current = None;
                reply(400, "text/plain", "Cannot update preview")
            }
        }
    }
}

pub(super) async fn serve(report: Report) -> Result<(), &'static str> {
    if report.visualizations.is_empty() {
        return Err("No HTML previews available");
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| FAILED)?;
    let host = listener.local_addr().map_err(|_| FAILED)?.to_string();
    let access = Arc::new(Access {
        host,
        key: Uuid::new_v4().simple().to_string(),
        state: Mutex::new(Live {
            report,
            current: None,
            until: Instant::now() + IDLE,
            done: false,
        }),
    });
    println!("Private preview  http://{}/#{}", access.host, access.key);
    std::io::stdout().flush().map_err(|_| FAILED)?;
    loop {
        let until = {
            let state = access.state.lock().await;
            if state.done || state.until <= Instant::now() {
                return Ok(());
            }
            state.until
        };
        let Ok(socket) = timeout_at(until, listener.accept()).await else {
            return Ok(());
        };
        let (socket, _) = socket.map_err(|_| FAILED)?;
        let shared = access.clone();
        let service = service_fn(move |req| {
            let access = shared.clone();
            async move { Ok::<_, Infallible>(access.handle(req).await) }
        });
        // Serve one bounded request at a time. No connection or event backlog.
        let _ = timeout(
            Duration::from_secs(8),
            http1::Builder::new()
                .keep_alive(false)
                .max_headers(48)
                .max_buf_size(32768)
                .serve_connection(TokioIo::new(socket), service),
        )
        .await;
    }
}
