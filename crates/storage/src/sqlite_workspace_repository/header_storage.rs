use super::*;
use insomnia_domain::{Header, Headers, SomniaMethod};

fn sample(count: usize) -> Workspace {
    let mut ws = Workspace::new("Storage");
    let mut folder = Collection::new("Samples");
    for i in 0..count {
        let entries = if i % 5 == 4 {
            vec![Header {
                name: "X-Input".into(),
                value: "fixture".into(),
                enabled: false,
            }]
        } else {
            Vec::new()
        };
        folder.requests.push(Request {
            id: Uuid::new_v4(),
            name: i.to_string(),
            method: SomniaMethod::Get,
            url: "https://example.test/".into(),
            headers: Headers { entries },
            query: Vec::new(),
            body: None,
            auth: None,
        });
    }
    ws.collections.push(folder);
    ws
}

#[tokio::test]
async fn writes_and_updates_protect_even_disabled_headers_and_read_legacy_rows() {
    let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let ws = sample(5);
    repo.save(&ws).await.unwrap();
    let folder = &ws.collections[0];
    let mut req = folder.requests[0].clone();
    let id = req.id.to_string();
    let stored = || {
        repo.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT headers_json FROM requests WHERE id=?1",
                [&id],
                |row| row.get::<_, String>(0),
            )
            .unwrap()
    };
    assert_eq!(stored(), "[]");
    req.headers = folder.requests[4].headers.clone();
    repo.update_request(ws.id, folder.id, req.clone())
        .await
        .unwrap();
    #[cfg(windows)]
    {
        assert!(stored().starts_with("rustsomnia:dpapi:v1:"));
        assert!(!stored().contains("fixture"));
    }
    let copy = repo.find_by_id(ws.id).await.unwrap().unwrap();
    for i in [0, 4] {
        let header = &copy.collections[0].requests[i].headers.entries[0];
        assert!(!header.enabled);
        assert_eq!(header.value, "fixture");
    }
    req.headers.entries.clear();
    repo.update_request(ws.id, folder.id, req).await.unwrap();
    assert_eq!(stored(), "[]");
    let legacy = secrets::seal("[]".to_owned()).unwrap();
    repo.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE requests SET headers_json=?1 WHERE headers_json='[]'",
            [legacy],
        )
        .unwrap();
    let copy = repo.find_by_id(ws.id).await.unwrap().unwrap();
    assert!(copy.collections[0].requests[0].headers.entries.is_empty());
    assert_eq!(copy.collections[0].requests[4].headers.entries.len(), 1);
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "timing comparison on Windows"]
async fn time_empty_header_reads() {
    let ws = sample(5000);
    let mut pair = Vec::new();
    for legacy in [true, false] {
        let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
        repo.save(&ws).await.unwrap();
        if legacy {
            let protected = secrets::seal("[]".into()).unwrap();
            assert_eq!(
                repo.conn
                    .lock()
                    .unwrap()
                    .execute(
                        "UPDATE requests SET headers_json=?1 WHERE headers_json='[]'",
                        [protected]
                    )
                    .unwrap(),
                4000
            );
        }
        pair.push(repo);
    }
    let mut samples = [Vec::new(), Vec::new()];
    for round in 0..6 {
        for j in 0..2 {
            let index = (round + j) % 2;
            let start = std::time::Instant::now();
            let copy = pair[index].find_by_id(ws.id).await.unwrap().unwrap();
            let elapsed = start.elapsed();
            let reqs = &copy.collections[0].requests;
            assert_eq!(reqs.len(), 5000);
            assert!(
                reqs.iter()
                    .enumerate()
                    .all(|(i, r)| r.headers.entries.len() == usize::from(i % 5 == 4))
            );
            if round != 0 {
                samples[index].push(elapsed);
            }
        }
    }
    for (name, times) in ["legacy", "empty list"].into_iter().zip(&mut samples) {
        times.sort();
        println!("{name} median {:?}", times[2]);
    }
}
