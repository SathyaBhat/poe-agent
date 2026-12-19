//! Tests for the wiki client against a mock server, plus one opt-in live check.

use poe_sources::wiki::{Lookup, WikiClient};
use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const UA: &str = "poe-agent-tests/0.1 (+https://github.com/SathyaBhat/poe-agent)";

fn missing(title: &str) -> serde_json::Value {
    json!({"query": {"pages": [{"title": title, "missing": true}]}})
}

fn page(title: &str) -> serde_json::Value {
    json!({"query": {"pages": [{
        "title": title,
        "extract": "Soulrend is a spell skill.\n\n\n== Gem level progression ==\n",
        "revisions": [{"slots": {"main": {"content":
            "{{Item\n|class_id = Active Skill Gem\n|gem_tags = Spell, Chaos\n|skill_id = X\n}}"}}}]
    }]}})
}

async fn mount(server: &MockServer, title: &str, body: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/api.php"))
        .and(query_param("titles", title))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn a_name_with_spaces_finds_the_squashed_title() {
    let server = MockServer::start().await;
    mount(&server, "Soul Rend", missing("Soul Rend")).await;
    mount(&server, "SoulRend", missing("SoulRend")).await;
    mount(&server, "Soulrend", page("Soulrend")).await;
    let client = WikiClient::with_base_url(UA, &server.uri()).unwrap();

    let Lookup::Page(page) = client.lookup(" Soul Rend ").await.unwrap() else {
        panic!("expected a page");
    };
    assert_eq!(page.title, "Soulrend");
    assert_eq!(page.url, format!("{}/wiki/Soulrend", server.uri()));
    assert_eq!(page.extract, "Soulrend is a spell skill.");
    assert_eq!(
        page.infobox,
        [
            ("class_id".to_owned(), "Active Skill Gem".to_owned()),
            ("gem_tags".to_owned(), "Spell, Chaos".to_owned()),
        ]
    );
}

#[tokio::test]
async fn an_unknown_name_returns_search_candidates() {
    let server = MockServer::start().await;
    mount(&server, "Golem Song", missing("Golem Song")).await;
    mount(&server, "GolemSong", missing("GolemSong")).await;
    mount(&server, "Golemsong", missing("Golemsong")).await;
    Mock::given(method("GET"))
        .and(path("/api.php"))
        .and(query_param("list", "search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"query": {"search": [{"title": "Rending Staff"}, {"title": "Golem"}]}}),
        ))
        .mount(&server)
        .await;
    let client = WikiClient::with_base_url(UA, &server.uri()).unwrap();

    assert_eq!(
        client.lookup("Golem Song").await.unwrap(),
        Lookup::NotFound {
            candidates: vec!["Rending Staff".into(), "Golem".into()]
        }
    );
}

#[tokio::test]
async fn http_errors_are_reported() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let client = WikiClient::with_base_url(UA, &server.uri()).unwrap();

    let error = client.lookup("Soulrend").await.unwrap_err();
    assert!(error.to_string().contains("HTTP 503"), "{error}");
}

/// `cargo test -p poe-sources --test wiki -- --ignored` checks the real wiki.
#[tokio::test]
#[ignore = "calls poe2wiki.net"]
async fn live_lookup_finds_soulrend() {
    let client = WikiClient::new(UA).unwrap();
    let Lookup::Page(page) = client.lookup("Soul Rend").await.unwrap() else {
        panic!("expected a page");
    };
    assert_eq!(page.title, "Soulrend");
    assert!(page.extract.contains("Decay"), "{}", page.extract);
}
