//! Tests for the poe2db client against saved pages, plus one opt-in live check.

use poe_sources::poe2db::{Lookup, Poe2DbClient, parse_page};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const UA: &str = "poe-agent-tests/0.1 (+https://github.com/SathyaBhat/poe-agent)";
const SOULREND: &str = include_str!("fixtures/poe2db_soulrend.html");
const RENDING_STAFF: &str = include_str!("fixtures/poe2db_rending_staff.html");
const KALANDRAS_TOUCH: &str = include_str!("fixtures/poe2db_kalandras_touch.html");

#[test]
fn a_gem_page_gives_its_popup_and_level_table() {
    let page = parse_page(SOULREND, "u").unwrap();
    assert_eq!(page.name, "Soulrend");
    let popup = page.popup.join("\n");
    for line in [
        "Spell",
        "Projectile, Chaos, Duration, Repeatable",
        "Cast Time: 0.80 sec",
        "Critical Hit Chance: 7.00%",
        "Deals (2 to 49) to (3 to 91) Chaos Damage",
        "Removes Decay on the enemy to do massively increased Damage",
    ] {
        assert!(popup.contains(line), "missing {line:?} in:\n{popup}");
    }
    // The raw stat ids poe2db hides stay out.
    assert!(!popup.contains("base is projectile"), "{popup}");

    assert_eq!(page.levels[0][0], "Level");
    assert!(
        page.levels[0][3].starts_with("Deals"),
        "{:?}",
        page.levels[0]
    );
    assert_eq!(page.levels[1][..4], ["1", "0", "4", "2, 3"]);
    assert_eq!(page.levels.len(), 41);
}

#[test]
fn a_base_type_page_gives_requirements_and_granted_skill() {
    let page = parse_page(RENDING_STAFF, "u").unwrap();
    assert_eq!(page.name, "Rending Staff");
    assert!(
        page.popup
            .contains(&"Requires: Level 33, 60 Int".to_owned()),
        "{:?}",
        page.popup
    );
    assert!(
        page.popup.contains(&"Grants Skill: Soulrend".to_owned()),
        "{:?}",
        page.popup
    );
    assert!(page.levels.is_empty());
}

#[test]
fn a_unique_page_gives_its_modifiers() {
    let page = parse_page(KALANDRAS_TOUCH, "u").unwrap();
    assert_eq!(page.name, "Kalandra's Touch");
    assert!(
        page.popup.contains(&"Reflects opposite Ring".to_owned()),
        "{:?}",
        page.popup
    );
}

#[tokio::test]
async fn names_map_to_pages_and_404_is_not_found() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/us/Rending_Staff"))
        .respond_with(ResponseTemplate::new(200).set_body_string(RENDING_STAFF))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let client = Poe2DbClient::with_base_url(UA, &server.uri()).unwrap();

    let Lookup::Page(page) = client.lookup("Rending Staff").await.unwrap() else {
        panic!("expected a page");
    };
    assert_eq!(page.url, format!("{}/us/Rending_Staff", server.uri()));
    assert_eq!(client.lookup("Golem Song").await.unwrap(), Lookup::NotFound);
}

#[tokio::test]
async fn a_changed_layout_is_an_error_not_an_empty_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html><body>new</body></html>"))
        .mount(&server)
        .await;
    let client = Poe2DbClient::with_base_url(UA, &server.uri()).unwrap();

    let error = client.lookup("Soulrend").await.unwrap_err();
    assert!(error.to_string().contains("no item popup"), "{error}");
}

/// `cargo test -p poe-sources --test poe2db -- --ignored` checks the real site.
#[tokio::test]
#[ignore = "calls poe2db.tw"]
async fn live_lookup_finds_soulrend() {
    let client = Poe2DbClient::new(UA).unwrap();
    let Lookup::Page(page) = client.lookup("Soulrend").await.unwrap() else {
        panic!("expected a page");
    };
    assert_eq!(page.name, "Soulrend");
    assert!(
        page.popup.iter().any(|l| l.starts_with("Cast Time")),
        "{:?}",
        page.popup
    );
    assert_eq!(page.levels[0][0], "Level");
}
