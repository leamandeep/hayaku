use std::time::Duration;

use axum::Json;
use serde_json::json;

const RELEASES_URL: &str = "https://api.github.com/repos/leamandeep/hayaku/releases/latest";

fn parse_version(text: &str) -> Vec<u32> {
    text.trim()
        .trim_start_matches('v')
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or(0)
        })
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let mut a = parse_version(latest);
    let mut b = parse_version(current);
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

pub(crate) async fn check_update() -> Json<serde_json::Value> {
    let current = env!("CARGO_PKG_VERSION");
    let client = match reqwest::Client::builder()
        .user_agent("hayaku-update-check")
        .timeout(Duration::from_secs(6))
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            return Json(json!({
                "current": current,
                "available": false,
                "error": err.to_string(),
            }));
        }
    };

    let response = client
        .get(RELEASES_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await;

    let response = match response {
        Ok(response) => response,
        Err(_) => {
            return Json(json!({
                "current": current,
                "available": false,
            }));
        }
    };

    if !response.status().is_success() {
        return Json(json!({
            "current": current,
            "available": false,
        }));
    }

    let text = match response.text().await {
        Ok(text) => text,
        Err(_) => {
            return Json(json!({
                "current": current,
                "available": false,
            }));
        }
    };

    let release: serde_json::Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(_) => {
            return Json(json!({
                "current": current,
                "available": false,
            }));
        }
    };

    let latest = release
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim_start_matches('v')
        .to_string();
    let url = release
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com/leamandeep/hayaku/releases/latest");

    Json(json!({
        "current": current,
        "latest": latest,
        "available": !latest.is_empty() && is_newer(&latest, current),
        "url": url,
    }))
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("v0.2.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("", "0.2.0"));
    }
}
