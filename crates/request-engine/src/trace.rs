//! One trace per HTTP operation. Never attribute a pooled connection to
//! a later request. Connector work can include a proxy and TLS negotiation.
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tower::{Layer, Service};

#[derive(Default)]
pub struct Trace {
    pub dns: Duration,
    pub connect: Duration,
    pub redirects: Vec<String>,
}
tokio::task_local! {pub static CURRENT:Arc<Mutex<Trace>>;}
pub fn redirect(status: u16, target: &reqwest::Url) {
    let _ = CURRENT.try_with(|t| {
        if let Ok(mut t) = t.lock() {
            t.redirects.push(format!(
                "{status} → {}{}",
                target.origin().ascii_serialization(),
                target.path()
            ))
        }
    });
}
#[derive(Clone)]
pub struct Meter;
#[derive(Clone)]
pub struct Timed<S>(S);
impl<S> Layer<S> for Meter {
    type Service = Timed<S>;
    fn layer(&self, inner: S) -> Self::Service {
        Timed(inner)
    }
}
impl<S, R> Service<R> for Timed<S>
where
    S: Service<R>,
    S::Future: Send + 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), S::Error>> {
        self.0.poll_ready(cx)
    }
    fn call(&mut self, req: R) -> Self::Future {
        let t = CURRENT.try_with(Arc::clone).ok();
        let start = Instant::now();
        let fut = self.0.call(req);
        Box::pin(async move {
            let result = fut.await;
            if let Some(t) = t
                && let Ok(mut t) = t.lock()
            {
                t.connect += start.elapsed()
            }
            result
        })
    }
}
impl Resolve for Meter {
    fn resolve(&self, name: Name) -> Resolving {
        let t = CURRENT.try_with(Arc::clone).ok();
        Box::pin(async move {
            let start = Instant::now();
            let addresses = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .collect::<Vec<_>>();
            if let Some(t) = t
                && let Ok(mut t) = t.lock()
            {
                t.dns += start.elapsed()
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}
