//! Client for the public VYTRON LABS tweak library.
//!
//! VYTRON is an offline application: it reads the machine, changes nothing on
//! its own and sends nothing about the user. This crate is the single exception,
//! and it is read-only — it fetches the list of approved tweaks so the library
//! can be browsed inside the application. No account, no machine data and no
//! usage data are sent.
//!
//! Everything except [`fetch`] is pure, so the parsing, pricing and URL rules
//! are unit-tested without a network.

#![forbid(unsafe_code)]

use std::time::Duration;

use serde::Deserialize;

/// Production library host.
pub const DEFAULT_BASE_URL: &str = "https://vytron-tr7g7j.freebuff.site";

/// Endpoint that returns the approved tweaks as JSON.
pub const LIBRARY_PATH: &str = "/api/library";

/// Commission kept by VYTRON LABS on a sale, in basis points. 150 bp = 1.5%.
pub const FEE_BPS: i64 = 150;

const USER_AGENT: &str = concat!("VYTRON/", env!("CARGO_PKG_VERSION"));

/// One approved tweak as the library publishes it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Tweak {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub risk: String,
    #[serde(default)]
    pub changes: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub undo: String,
    #[serde(default)]
    pub price_cents: i64,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub views: i64,
    #[serde(default)]
    pub fork_count: i64,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

impl Tweak {
    pub fn is_paid(&self) -> bool {
        self.price_cents > 0
    }

    /// Price as shown to a reader, e.g. `$4.99` or `Free`.
    pub fn price_label(&self) -> String {
        price_label(self.price_cents, &self.currency)
    }

    /// Public page of this tweak on the library site.
    pub fn page_url(&self, base: &str) -> String {
        tweak_url(base, &self.slug)
    }
}

/// A fetched library page: the tweaks plus the counters shown beside them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Library {
    pub tweaks: Vec<Tweak>,
    pub approved: i64,
    pub members: i64,
    pub fee_bps: i64,
}

#[derive(Debug, Default, Deserialize)]
struct Payload {
    #[serde(default)]
    tweaks: Vec<Tweak>,
    #[serde(default)]
    stats: Stats,
    #[serde(default = "default_fee_bps")]
    fee_bps: i64,
}

#[derive(Debug, Default, Deserialize)]
struct Stats {
    #[serde(default)]
    tweaks: i64,
    #[serde(default)]
    members: i64,
}

fn default_fee_bps() -> i64 {
    FEE_BPS
}

/// The library host. `VYTRON_LIBRARY_URL` overrides it, which is how a local
/// build is pointed at a test server.
pub fn base_url() -> String {
    std::env::var("VYTRON_LIBRARY_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

/// Build the library request URL, optionally with a search term.
pub fn library_url(base: &str, query: &str) -> String {
    let base = base.trim_end_matches('/');
    let query = query.trim();
    if query.is_empty() {
        format!("{base}{LIBRARY_PATH}")
    } else {
        format!("{base}{LIBRARY_PATH}?q={}", encode(query))
    }
}

/// Build the public page URL of one tweak.
pub fn tweak_url(base: &str, slug: &str) -> String {
    let base = base.trim_end_matches('/');
    format!("{base}/t/{}", encode(slug))
}

/// Read a library answer. A malformed answer is an error, never an empty list:
/// an empty library and a broken answer must not look the same in the interface.
pub fn parse_library(body: &str) -> Result<Library, String> {
    let payload: Payload = serde_json::from_str(body)
        .map_err(|error| format!("The library answer could not be read: {error}"))?;
    Ok(Library {
        tweaks: payload.tweaks,
        approved: payload.stats.tweaks,
        members: payload.stats.members,
        fee_bps: payload.fee_bps,
    })
}

/// Fetch the approved tweaks. Blocks the calling thread; call it from a worker.
pub fn fetch(base: &str, query: &str) -> Result<Library, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .user_agent(USER_AGENT)
        .build();
    let url = library_url(base, query);
    let response = agent
        .get(&url)
        .set("accept", "application/json")
        .call()
        .map_err(|error| match error {
            ureq::Error::Status(code, _) => format!("The library answered with HTTP {code}."),
            ureq::Error::Transport(transport) => {
                format!("The library could not be reached: {transport}.")
            }
        })?;
    let body = response
        .into_string()
        .map_err(|error| format!("The library answer could not be read: {error}"))?;
    parse_library(&body)
}

/// Commission VYTRON LABS keeps on a sale, rounded to the smallest currency unit.
pub fn fee_for(cents: i64) -> i64 {
    if cents <= 0 {
        return 0;
    }
    ((cents as f64 * FEE_BPS as f64) / 10_000.0).round() as i64
}

/// What the seller keeps after the commission.
pub fn net_for(cents: i64) -> i64 {
    (cents - fee_for(cents)).max(0)
}

/// Price label for a stored amount.
pub fn price_label(cents: i64, currency: &str) -> String {
    if cents <= 0 {
        return "Free".to_string();
    }
    let symbol = match currency {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "INR" => "₹",
        "NGN" => "₦",
        "JPY" => "¥",
        "CAD" => "CA$",
        "AUD" => "A$",
        "BRL" => "R$",
        _ => "",
    };
    let amount = cents as f64 / 100.0;
    if symbol.is_empty() {
        format!("{amount:.2} {}", currency.to_uppercase())
    } else {
        format!("{symbol}{amount:.2}")
    }
}

/// Percent-encode everything outside the unreserved set, so a search term or a
/// slug cannot break the request URL.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "app": "vytron",
        "api": 1,
        "library_url": "https://example.test/tweaks",
        "fee_bps": 150,
        "stats": { "tweaks": 3, "forks": 4, "members": 9 },
        "tweaks": [
            {
                "id": "a1",
                "slug": "trim-startup-noise-a1",
                "title": "Trim startup noise",
                "summary": "Disable two updater entries.",
                "category": "startup",
                "platform": "windows",
                "risk": "low",
                "changes": "Disable Foo Updater at login.",
                "body": "Long explanation.",
                "undo": "Re-enable Foo Updater in the same list.",
                "price_cents": 499,
                "currency": "USD",
                "views": 12,
                "fork_count": 2,
                "author": "ada",
                "created_at": "2026-12-09T00:00:00Z",
                "updated_at": "2026-12-09T00:00:00Z"
            }
        ]
    }"#;

    #[test]
    fn reads_a_library_answer() {
        let library = parse_library(SAMPLE).expect("sample must parse");
        assert_eq!(library.approved, 3);
        assert_eq!(library.members, 9);
        assert_eq!(library.fee_bps, 150);
        assert_eq!(library.tweaks.len(), 1);
        let tweak = &library.tweaks[0];
        assert_eq!(tweak.title, "Trim startup noise");
        assert_eq!(tweak.author, "ada");
        assert!(tweak.is_paid());
        assert_eq!(tweak.price_label(), "$4.99");
        assert_eq!(
            tweak.page_url("https://example.test/"),
            "https://example.test/t/trim-startup-noise-a1"
        );
    }

    #[test]
    fn missing_fields_do_not_fail_the_parse() {
        let library = parse_library(r#"{"tweaks":[{"title":"Bare"}]}"#).expect("must parse");
        assert_eq!(library.tweaks[0].title, "Bare");
        assert_eq!(library.tweaks[0].price_label(), "Free");
        assert_eq!(library.fee_bps, FEE_BPS);
    }

    #[test]
    fn a_broken_answer_is_an_error() {
        assert!(parse_library("<html>not json</html>").is_err());
    }

    #[test]
    fn urls_are_built_and_encoded() {
        assert_eq!(
            library_url("https://example.test/", ""),
            "https://example.test/api/library"
        );
        assert_eq!(
            library_url("https://example.test", "ssd trim"),
            "https://example.test/api/library?q=ssd%20trim"
        );
        assert_eq!(
            tweak_url("https://example.test/", "a/b"),
            "https://example.test/t/a%2Fb"
        );
    }

    #[test]
    fn the_commission_is_one_and_a_half_percent() {
        assert_eq!(fee_for(499), 7);
        assert_eq!(net_for(499), 492);
        assert_eq!(fee_for(1000), 15);
        assert_eq!(net_for(1000), 985);
        assert_eq!(fee_for(0), 0);
        assert_eq!(fee_for(50), 1);
    }

    #[test]
    fn prices_use_the_currency() {
        assert_eq!(price_label(0, "USD"), "Free");
        assert_eq!(price_label(499, "USD"), "$4.99");
        assert_eq!(price_label(1200, "EUR"), "€12.00");
        assert_eq!(price_label(250000, "NGN"), "₦2500.00");
        assert_eq!(price_label(100, "CHF"), "1.00 CHF");
    }
}
