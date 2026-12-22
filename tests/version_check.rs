//! Conflict detection on `PUT /api/data` via `ETag` and `If-Match`.

mod common;

use axum::http::StatusCode;
use common::{Response, TestApp};
use serde_json::{Value, json};

fn etag(r: &Response) -> String {
    r.headers["etag"].to_str().unwrap().to_owned()
}

fn board(id: &str) -> Value {
    json!({ "tasks": [{ "id": id, "status": "todo" }] })
}

async fn put_if(t: &TestApp, tag: &str, doc: Value) -> Response {
    t.send("PUT", "/api/data", &[("if-match", tag)], Some(doc))
        .await
}

#[tokio::test]
async fn stale_save_is_refused_and_changes_nothing() {
    let t = TestApp::new("");
    // The default board has a version too, so the first save is protected.
    let first = etag(&t.get("/api/data").await);
    let saved = put_if(&t, &first, board("a")).await;
    assert_eq!(saved.status, StatusCode::OK);

    let stale = put_if(&t, &first, board("b")).await;
    assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED);
    let now = t.get("/api/data").await;
    assert_eq!(now.json(), board("a"));

    // The version from the save response works for the next save.
    assert_eq!(etag(&saved), etag(&now));
    let next = put_if(&t, &etag(&saved), board("b")).await;
    assert_eq!(next.status, StatusCode::OK);
    assert_eq!(t.get("/api/data").await.json(), board("b"));
}

#[tokio::test]
async fn save_without_if_match_still_overwrites() {
    let t = TestApp::new("");
    for id in ["a", "b"] {
        let r = t.send("PUT", "/api/data", &[], Some(board(id))).await;
        assert_eq!(r.status, StatusCode::OK);
    }
    assert_eq!(t.get("/api/data").await.json(), board("b"));
}

#[tokio::test]
async fn archiving_makes_older_copies_stale() {
    let t = TestApp::new("");
    let before = etag(&t.send("PUT", "/api/data", &[], Some(board("a"))).await);
    let body = json!({ "taskIds": ["a"] });
    t.send("POST", "/api/archive", &[], Some(body)).await;
    assert_eq!(
        put_if(&t, &before, board("a")).await.status,
        StatusCode::PRECONDITION_FAILED
    );

    // Dropped tasks: saved, but no version, as the client's copy differs.
    let current = etag(&t.get("/api/data").await);
    let r = put_if(&t, &current, board("a")).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(!r.headers.contains_key("etag"));
}

#[tokio::test]
async fn conditional_save_does_not_replace_corrupt_board() {
    let t = TestApp::new("");
    std::fs::write(t.path("data.json"), "{").unwrap();
    let r = put_if(&t, "\"x\"", board("a")).await;
    assert_eq!(r.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(std::fs::read_to_string(t.path("data.json")).unwrap(), "{");
}

#[tokio::test]
async fn browsers_on_other_origins_can_use_versions() {
    let t = TestApp::new("");
    let origin = ("origin", "http://localhost:3000");
    let r = t.send("GET", "/api/data", &[origin], None).await;
    assert_eq!(r.headers["access-control-expose-headers"], "etag");
    let preflight = [
        origin,
        ("access-control-request-method", "PUT"),
        ("access-control-request-headers", "content-type,if-match"),
    ];
    let r = t.send("OPTIONS", "/api/data", &preflight, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["access-control-allow-headers"], "*");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_one_of_many_simultaneous_saves_wins() {
    let t = std::sync::Arc::new(TestApp::new(""));
    let tag = etag(&t.get("/api/data").await);
    let handles: Vec<_> = (0..20)
        .map(|i| {
            let (t, tag) = (t.clone(), tag.clone());
            tokio::spawn(async move { put_if(&t, &tag, board(&format!("t{i}"))).await.status })
        })
        .collect();
    let mut saved = 0;
    for h in handles {
        match h.await.unwrap() {
            StatusCode::OK => saved += 1,
            status => assert_eq!(status, StatusCode::PRECONDITION_FAILED),
        }
    }
    assert_eq!(saved, 1);
}
