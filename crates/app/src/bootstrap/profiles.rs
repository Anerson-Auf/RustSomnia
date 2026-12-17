use super::{RequestEngine, SessionScope};
use ring::digest::{SHA256, digest};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::sync::OnceCell;
const LIMIT: usize = 16;

#[derive(PartialEq, Eq)]
struct Key {
    scope: SessionScope,
    origin: String,
    proxy: [u8; 32],
    identity: Option<[u8; 32]>,
    ca: Option<[u8; 32]>,
}

fn fingerprint(bytes: &[u8]) -> [u8; 32] {
    digest(&SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA256 length")
}

type Slot = Arc<OnceCell<Arc<RequestEngine>>>;

#[derive(Default)]
pub(super) struct Clients(Mutex<VecDeque<(Key, Slot)>>);
impl Clients {
    fn slot(&self, key: Key) -> Slot {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let slot = entries
            .iter()
            .position(|(existing, _)| existing == &key)
            .and_then(|i| entries.remove(i))
            .map(|(_, slot)| slot)
            .unwrap_or_default();
        entries.push_front((key, slot.clone()));
        entries.truncate(LIMIT);
        slot
    }

    pub(super) async fn get(
        &self,
        scope: SessionScope,
        base: &RequestEngine,
        origin: &str,
        proxy: &str,
        identity: Option<&[u8]>,
        ca: Option<&[u8]>,
    ) -> Result<Arc<RequestEngine>, reqwest::Error> {
        // Check the bytes read for this send. Replacing a PEM in place must
        // invalidate the pool even when the file size and timestamp match.
        let key = Key {
            scope,
            origin: origin.into(),
            proxy: fingerprint(proxy.as_bytes()),
            identity: identity.map(fingerprint),
            ca: ca.map(fingerprint),
        };
        self.slot(key)
            .get_or_try_init(|| async {
                base.with_transport((!proxy.is_empty()).then_some(proxy), identity, ca)
                    .map(Arc::new)
            })
            .await
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
        time::{Duration, timeout},
    };
    use uuid::Uuid;

    #[tokio::test]
    async fn repeated_sends_share_one_proxy_connection() {
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", proxy.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (socket, _) = proxy.accept().await.unwrap();
            let mut client = BufReader::new(socket);
            for _ in 0..2 {
                let mut line = String::new();
                while !line.ends_with("\r\n\r\n") {
                    assert_ne!(client.read_line(&mut line).await.unwrap(), 0);
                }
                assert!(line.starts_with("GET http://store.invalid/orders "));
                client
                    .get_mut()
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .await
                    .unwrap();
            }
        });
        let cache = Clients::default();
        let base = RequestEngine::new();
        let scope = SessionScope(Uuid::new_v4(), None);
        timeout(Duration::from_secs(5), async {
            for _ in 0..2 {
                let engine = cache
                    .get(scope, &base, "http://store.invalid", &url, None, None)
                    .await
                    .unwrap();
                let result = engine
                    .client()
                    .get("http://store.invalid/orders")
                    .send()
                    .await
                    .unwrap();
                assert_eq!(result.text().await.unwrap(), "ok");
            }
            server.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn sessions_origins_and_transport_settings_are_isolated_and_bounded() {
        let cache = Clients::default();
        let base = RequestEngine::new();
        let scope = SessionScope(Uuid::new_v4(), None);
        let origin = "https://store.invalid";
        let proxy = "http://127.0.0.1:8765";
        let a = cache
            .get(scope, &base, origin, proxy, None, None)
            .await
            .unwrap();
        for (s, o, p) in [
            (SessionScope(Uuid::new_v4(), None), origin, proxy),
            (SessionScope(scope.0, Some(Uuid::new_v4())), origin, proxy),
            (scope, "https://store.invalid:8443", proxy),
            (scope, origin, "http://127.0.0.1:8766"),
        ] {
            let other = cache.get(s, &base, o, p, None, None).await.unwrap();
            assert!(!Arc::ptr_eq(&a, &other));
        }
        assert!(
            cache
                .get(scope, &base, origin, proxy, Some(b"invalid"), None)
                .await
                .is_err()
        );
        assert!(Arc::ptr_eq(
            &a,
            &cache
                .get(scope, &base, origin, proxy, None, None)
                .await
                .unwrap()
        ));
        for i in 0..=LIMIT {
            cache
                .get(
                    scope,
                    &base,
                    &format!("https://test-{i}.invalid"),
                    proxy,
                    None,
                    None,
                )
                .await
                .unwrap();
        }
        assert_eq!(cache.0.lock().unwrap().len(), LIMIT);
        assert!(!Arc::ptr_eq(
            &a,
            &cache
                .get(scope, &base, origin, proxy, None, None)
                .await
                .unwrap()
        ));
    }
}
