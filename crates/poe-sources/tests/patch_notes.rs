//! Tests for the patch-notes fetcher against a mock server, plus one opt-in live check.

use std::collections::HashMap;

use poe_sources::patch_notes::{
    Error, PatchNotesSource, Poe2CommunityClient, PostStatus, classify,
};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const UA: &str = "poe-agent-tests/0.1 (+https://github.com/SathyaBhat/poe-agent)";
const LIST: &str = include_str!("fixtures/patch_notes_list.json");

async fn mock_with(body: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/internal-api/community/posts"))
        .and(query_param("tags[]", "patch-notes"))
        .and(query_param("sort", "new"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn parses_recorded_list() {
    let server = mock_with(LIST).await;
    let client = Poe2CommunityClient::with_base_url(UA, &server.uri()).unwrap();

    let posts = client.latest(40).await.unwrap();

    let titles: Vec<&str> = posts.iter().map(|p| p.title.as_str()).collect();
    assert_eq!(titles.len(), 8);
    assert_eq!(titles[0], "1.0.0 Hotfix 7");
    assert_eq!(
        titles[7],
        "Content Update 1.0.0 — Path of Exile 2: Full Release"
    );
    assert!(posts.windows(2).all(|w| w[0].created_at >= w[1].created_at));
    assert_eq!(posts[0].id, 4505);
    assert_eq!(
        posts[0].url,
        format!("{}/community/post/4505", server.uri())
    );
    assert!(posts.iter().all(|p| p.content_hash.len() == 64));
}

#[tokio::test]
async fn classify_skips_unchanged_and_flags_edits() {
    let server = mock_with(LIST).await;
    let client = Poe2CommunityClient::with_base_url(UA, &server.uri()).unwrap();
    let posts = client.latest(40).await.unwrap();

    // First run: everything is new.
    assert!(
        classify(&posts, &HashMap::new())
            .iter()
            .all(|(_, s)| *s == PostStatus::New)
    );

    // Second run with the same hashes: nothing to do.
    let mut known: HashMap<u64, String> = posts
        .iter()
        .map(|p| (p.id, p.content_hash.clone()))
        .collect();
    assert!(
        classify(&posts, &known)
            .iter()
            .all(|(_, s)| *s == PostStatus::Unchanged)
    );

    // GGG edits Hotfix 7: only that post is reprocessed.
    known.insert(4505, "stale".into());
    let todo: Vec<u64> = classify(&posts, &known)
        .into_iter()
        .filter(|(_, s)| *s != PostStatus::Unchanged)
        .map(|(p, s)| {
            assert_eq!(s, PostStatus::Changed);
            p.id
        })
        .collect();
    assert_eq!(todo, vec![4505]);
}

#[tokio::test]
async fn http_errors_are_reported_with_retry_after() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "120"))
        .mount(&server)
        .await;
    let client = Poe2CommunityClient::with_base_url(UA, &server.uri()).unwrap();

    match client.latest(3).await {
        Err(Error::Status {
            status,
            retry_after,
            ..
        }) => {
            assert_eq!(status.as_u16(), 429);
            assert_eq!(retry_after, Some(120));
        }
        other => panic!("expected a status error, got {other:?}"),
    }
}

#[tokio::test]
async fn changed_api_shape_fails_loudly() {
    let server = mock_with(r#"{"posts": []}"#).await;
    let client = Poe2CommunityClient::with_base_url(UA, &server.uri()).unwrap();

    assert!(matches!(
        client.latest(3).await,
        Err(Error::UnexpectedShape { .. })
    ));
}

/// Hits the real API. Run with `cargo test -p poe-sources -- --ignored`.
#[tokio::test]
#[ignore = "network: calls pathofexile2.com"]
async fn live_latest_three() {
    let client = Poe2CommunityClient::new(UA).unwrap();
    let posts = client.latest(3).await.unwrap();
    assert_eq!(posts.len(), 3);
    for p in &posts {
        println!(
            "{} | {} | {} | {}",
            p.id,
            p.created_at,
            p.title,
            &p.content_hash[..12]
        );
    }

    let known = posts
        .iter()
        .map(|p| (p.id, p.content_hash.clone()))
        .collect();
    let again = client.latest(3).await.unwrap();
    assert!(
        classify(&again, &known)
            .iter()
            .all(|(_, s)| *s == PostStatus::Unchanged)
    );
}

fn generated_page(ids: std::ops::Range<u64>, total: u64) -> String {
    let posts: Vec<serde_json::Value> = ids
        .map(|id| {
            serde_json::json!({
                "id": id, "title": format!("Post {id}"),
                "createTime": "2026-12-13T03:16:09+00:00", "type": "patch_notes",
                "tags": [{"id": "patch-notes"}], "author": {"name": "a"},
                "content": {"type": "doc", "content": []}
            })
        })
        .collect();
    serde_json::json!({
        "data": posts,
        "meta": {"pagination": {"count": posts.len(), "total": total}}
    })
    .to_string()
}

#[tokio::test]
async fn pages_through_the_whole_history() {
    let server = MockServer::start().await;
    for (offset, ids) in [("0", 0..40), ("40", 40..80), ("80", 80..95)] {
        Mock::given(method("GET"))
            .and(path("/internal-api/community/posts"))
            .and(query_param("offset", offset))
            .and(query_param("limit", "40"))
            .respond_with(ResponseTemplate::new(200).set_body_string(generated_page(ids, 95)))
            .expect(1)
            .mount(&server)
            .await;
    }
    let client = Poe2CommunityClient::with_base_url(UA, &server.uri()).unwrap();

    let posts = client
        .latest(poe_sources::patch_notes::MAX_POSTS)
        .await
        .unwrap();

    assert_eq!(posts.len(), 95);
    assert!(posts.iter().enumerate().all(|(i, p)| p.id == i as u64));
}

#[tokio::test]
async fn a_small_limit_takes_one_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(query_param("offset", "0"))
        .and(query_param("limit", "5"))
        .respond_with(ResponseTemplate::new(200).set_body_string(generated_page(0..5, 95)))
        .expect(1)
        .mount(&server)
        .await;
    let client = Poe2CommunityClient::with_base_url(UA, &server.uri()).unwrap();

    assert_eq!(client.latest(5).await.unwrap().len(), 5);
}

/// Pages through the whole real history. Run with `cargo test -p poe-sources -- --ignored`.
#[tokio::test]
#[ignore = "network: calls pathofexile2.com"]
async fn live_whole_history() {
    let client = Poe2CommunityClient::new(UA).unwrap();
    let posts = client
        .latest(poe_sources::patch_notes::MAX_POSTS)
        .await
        .unwrap();
    println!(
        "{} posts, oldest {}",
        posts.len(),
        posts.last().unwrap().title
    );
    assert!(posts.len() >= 20);
    assert!(posts.windows(2).all(|w| w[0].id != w[1].id));
}
