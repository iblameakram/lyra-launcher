use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_FRIENDS: usize = 24;
const THUMBNAIL_RETRY_DELAY: Duration = Duration::from_millis(450);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RobloxUser {
    pub id: u64,
    pub name: String,
    pub display_name: String,
    pub avatar_path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FriendEntry {
    pub id: u64,
    pub name: String,
    pub display_name: String,
    pub presence: String, // "online" | "in_game" | "in_studio" | "offline" | "public"
    pub last_location: Option<String>,
    pub avatar_path: Option<String>,
    #[serde(default)]
    pub game_icon_path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfileBundle {
    pub user: RobloxUser,
    pub friends: Vec<FriendEntry>,
    pub presence_authenticated: bool,
    pub note: String,
}

fn curl_json(url: &str, post_body: Option<&str>, auth_cookie: Option<&str>) -> Result<Value, String> {
    if !url.starts_with("https://") {
        return Err("Refusing non-HTTPS URL".into());
    }
    let mut cmd = Command::new("curl");
    cmd.args([
        "--silent",
        "--show-error",
        "--max-time",
        "8",
        "--proto",
        "=https",
        "--fail-with-body",
        "-H",
        "Accept: application/json",
    ]);
    if let Some(body) = post_body {
        cmd.args(["-X", "POST", "-H", "Content-Type: application/json", "--data", body]);
    }
    // Pass optional in-memory cookie via stdin config (-K -) so it never shows up in argv / ps.
    let mut stdin_cfg = None;
    if let Some(cookie) = auth_cookie {
        if cookie.contains(['\r', '\n', '"', '\\']) {
            return Err("Invalid characters in LYRA_ROBLOSECURITY".into());
        }
        cmd.args(["-K", "-"]);
        stdin_cfg = Some(format!("header = \"Cookie: .ROBLOSECURITY={cookie}\"\n"));
    }
    cmd.arg(url);

    let out = if let Some(cfg) = stdin_cfg {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed launching curl: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(cfg.as_bytes());
        }
        child
            .wait_with_output()
            .map_err(|e| format!("curl failed: {e}"))?
    } else {
        cmd.output().map_err(|e| format!("Failed launching curl: {e}"))?
    };

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Request failed for {url}: {}", err.trim()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("Invalid JSON from {url}: {e}"))
}

fn has_http_status(lower: &str, code: &str) -> bool {
    if let Some((_, rest)) = lower.split_once("returned error:") {
        return rest
            .trim_start()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            == Some(code);
    }
    let detail = if lower.starts_with("request failed for https://") {
        lower.split_once(": ").map(|(_, rest)| rest).unwrap_or(lower)
    } else {
        lower
    };
    detail
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| tok == code)
}

pub fn categorize_roblox_error(err: &str) -> &'static str {
    let lower = err.to_ascii_lowercase();
    if has_http_status(&lower, "401") {
        "auth_expired"
    } else if has_http_status(&lower, "403") {
        "forbidden"
    } else if has_http_status(&lower, "429") {
        "rate_limited"
    } else if lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("curl: (28)")
    {
        "timeout"
    } else if lower.contains("could not resolve")
        || lower.contains("failed to connect")
        || lower.contains("network is unreachable")
        || lower.contains("connection reset")
        || lower.contains("connection refused")
        || lower.contains("curl: (6)")
        || lower.contains("curl: (7)")
    {
        "network"
    } else {
        "other"
    }
}

fn extract_thumbnail_url(item: &Value) -> Result<Option<&str>, &'static str> {
    let state = item["state"].as_str().unwrap_or("");
    let url = item["imageUrl"].as_str().filter(|s| !s.is_empty());
    match state {
        "Blocked" => Err("blocked"),
        "Pending" if url.is_none() => Ok(None),
        _ => url.map(Some).ok_or("unavailable"),
    }
}

pub fn is_allowed_cdn_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Reject userinfo (@), explicit ports (:), backslashes, empty labels, or non-host bytes.
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains(':')
        || authority.starts_with('.')
        || authority.ends_with('.')
        || authority.contains("..")
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return false;
    }
    let host = authority.to_ascii_lowercase();
    host == "rbxcdn.com" || host.ends_with(".rbxcdn.com")
}

fn download_avatar_png(url: &str, dest: &Path) -> Result<String, String> {
    if !is_allowed_cdn_url(url) {
        return Err(format!("Rejected unexpected image host: {url}"));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // No --location: prevents redirects from escaping the rbxcdn.com host allowlist.
    let out = Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--max-time",
            "8",
            "--proto",
            "=https",
            "--fail",
            "--max-filesize",
            &MAX_IMAGE_BYTES.to_string(),
            url,
        ])
        .output()
        .map_err(|e| format!("curl image download failed: {e}"))?;
    if !out.status.success() || out.stdout.len() < 8 || out.stdout.len() > MAX_IMAGE_BYTES {
        return Err("Failed downloading avatar image".into());
    }
    // Verify PNG signature before caching/displaying
    if &out.stdout[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err("Downloaded avatar is not a valid PNG".into());
    }
    fs::write(dest, &out.stdout).map_err(|e| e.to_string())?;
    Ok(dest.display().to_string())
}

pub fn fetch_user_skin(user_id: u64, cache_dir: &Path) -> Result<String, String> {
    let url = format!(
        "https://thumbnails.roblox.com/v1/users/avatar?userIds={user_id}&size=420x420&format=Png&isCircular=false"
    );
    let mut img_url = None;
    for attempt in 0..=1 {
        if attempt == 1 {
            thread::sleep(THUMBNAIL_RETRY_DELAY);
        }
        let data = curl_json(&url, None, None)?;
        let item = data["data"]
            .as_array()
            .and_then(|arr| arr.first())
            .ok_or_else(|| "Avatar thumbnail unavailable".to_string())?;
        match extract_thumbnail_url(item) {
            Ok(Some(u)) => {
                img_url = Some(u.to_string());
                break;
            }
            Ok(None) if attempt == 0 => continue,
            Ok(None) => return Err("Avatar thumbnail still pending".into()),
            Err("blocked") => return Err("Avatar thumbnail blocked".into()),
            Err(_) => return Err("Avatar thumbnail unavailable".into()),
        }
    }
    let img_url = img_url.ok_or_else(|| "Avatar thumbnail unavailable".to_string())?;
    let dest = cache_dir.join(format!("{user_id}_full.png"));
    download_avatar_png(&img_url, &dest)
}

fn fetch_thumbnail_batch(
    base_url: &str,
    id_param: &str,
    ids: &[u64],
    query_tail: &str,
    cache_dir: &Path,
    suffix: &str,
) -> HashMap<u64, String> {
    let mut map = HashMap::new();
    let mut pending = ids.to_vec();
    for attempt in 0..=1 {
        if pending.is_empty() {
            break;
        }
        if attempt == 1 {
            thread::sleep(THUMBNAIL_RETRY_DELAY);
        }
        let joined = pending
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let url = format!("{base_url}?{id_param}={joined}&{query_tail}");
        let Ok(data) = curl_json(&url, None, None) else {
            break;
        };
        let Some(arr) = data["data"].as_array() else {
            break;
        };
        let mut next_pending = Vec::new();
        for item in arr {
            let Some(tid) = item["targetId"].as_u64() else {
                continue;
            };
            match extract_thumbnail_url(item) {
                Ok(Some(img_url)) => {
                    let dest = cache_dir.join(format!("{tid}_{suffix}.png"));
                    if let Ok(path) = download_avatar_png(img_url, &dest) {
                        map.insert(tid, path);
                    }
                }
                Ok(None) if attempt == 0 => next_pending.push(tid),
                _ => {}
            }
        }
        pending = next_pending;
    }
    map
}

fn fetch_headshots(ids: &[u64], cache_dir: &Path) -> HashMap<u64, String> {
    fetch_thumbnail_batch(
        "https://thumbnails.roblox.com/v1/users/avatar-headshot",
        "userIds",
        ids,
        "size=150x150&format=Png&isCircular=true",
        cache_dir,
        "head",
    )
}

fn fetch_presence(
    ids: &[u64],
    cookie: &str,
) -> Result<HashMap<u64, (String, Option<String>, Option<u64>)>, String> {
    let mut map = HashMap::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let body = json!({ "userIds": ids }).to_string();
    let data = curl_json(
        "https://presence.roblox.com/v1/presence/users",
        Some(&body),
        Some(cookie),
    )?;
    let arr = data["userPresences"]
        .as_array()
        .ok_or_else(|| "Unexpected presence response format".to_string())?;
    for p in arr {
        let Some(uid) = p["userId"].as_u64() else {
            continue;
        };
        let status = match p["userPresenceType"].as_i64().unwrap_or(0) {
            2 => "in_game",
            3 => "in_studio",
            1 => "online",
            _ => "offline",
        };
        let loc = p["lastLocation"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let universe_id = (status == "in_game")
            .then(|| p["universeId"].as_u64().filter(|&id| id > 0))
            .flatten();
        map.insert(uid, (status.to_string(), loc, universe_id));
    }
    Ok(map)
}

pub fn load_profile_bundle(username: &str, cache_dir: &Path) -> Result<ProfileBundle, String> {
    let clean = username.trim();
    if clean.is_empty() || clean.len() > 32 || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Enter a valid Roblox username (letters, digits, underscore).".into());
    }
    let body = json!({
        "usernames": [clean],
        "excludeBannedUsers": false
    })
    .to_string();
    let user_resp = curl_json("https://users.roblox.com/v1/usernames/users", Some(&body), None)?;
    let first = user_resp["data"]
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or_else(|| format!("Roblox user '{clean}' not found."))?;
    let id = first["id"].as_u64().ok_or("Missing user id")?;
    let name = first["name"].as_str().unwrap_or(clean).to_string();
    let display_name = first["displayName"].as_str().unwrap_or(&name).to_string();
    let avatar_path = fetch_user_skin(id, cache_dir).ok();

    // Optional in-memory presence token only; never read Sober's cookies file or save tokens to disk.
    let env_cookie = env::var("LYRA_ROBLOSECURITY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let friends_url = format!("https://friends.roblox.com/v1/users/{id}/friends");
    let friends_result = curl_json(&friends_url, None, env_cookie.as_deref());
    let mut raw_friends: Vec<(u64, String, String, Option<i64>)> = Vec::new();
    let mut friends_err: Option<String> = None;
    match friends_result {
        Ok(friends_resp) => {
            if let Some(arr) = friends_resp["data"].as_array() {
                for item in arr.iter().take(MAX_FRIENDS) {
                    if let Some(fid) = item["id"].as_u64() {
                        let fname = item["name"].as_str().unwrap_or("Player").to_string();
                        let fdisp = item["displayName"].as_str().unwrap_or(&fname).to_string();
                        let ptype = item["presenceType"].as_i64();
                        raw_friends.push((fid, fname, fdisp, ptype));
                    }
                }
            }
        }
        Err(e) => friends_err = Some(e),
    }

    let ids: Vec<u64> = raw_friends.iter().map(|(fid, _, _, _)| *fid).collect();
    let headshots = fetch_headshots(&ids, cache_dir);

    let (presence_map, presence_authenticated, presence_err) = match env_cookie.as_deref() {
        Some(cookie) => match fetch_presence(&ids, cookie) {
            Ok(m) => (m, true, None),
            Err(e) => (HashMap::new(), false, Some(e)),
        },
        None => (HashMap::new(), false, None),
    };

    let mut universe_ids: Vec<u64> = presence_map
        .values()
        .filter_map(|(status, _, uid)| (status == "in_game").then_some(*uid).flatten())
        .collect();
    universe_ids.sort_unstable();
    universe_ids.dedup();
    let game_icons = fetch_thumbnail_batch(
        "https://thumbnails.roblox.com/v1/games/icons",
        "universeIds",
        &universe_ids,
        "size=150x150&format=Png&isCircular=false",
        cache_dir,
        "game",
    );

    let mut friends: Vec<FriendEntry> = raw_friends
        .into_iter()
        .map(|(fid, fname, fdisp, fallback_ptype)| {
            let (presence, last_location, universe_id) = presence_map
                .get(&fid)
                .cloned()
                .unwrap_or_else(|| {
                    let status = match (presence_authenticated, fallback_ptype) {
                        (true, Some(2)) => "in_game",
                        (true, Some(3)) => "in_studio",
                        (true, Some(1)) => "online",
                        (true, Some(0)) => "offline",
                        _ => "public",
                    };
                    (status.to_string(), None, None)
                });
            let game_icon_path = if presence == "in_game" {
                universe_id.and_then(|u| game_icons.get(&u).cloned())
            } else {
                None
            };
            FriendEntry {
                id: fid,
                name: fname,
                display_name: fdisp,
                presence,
                last_location,
                avatar_path: headshots.get(&fid).cloned(),
                game_icon_path,
            }
        })
        .collect();

    // Sort active friends first (in_game > in_studio > online > public > offline)
    friends.sort_by_key(|f| match f.presence.as_str() {
        "in_game" => 0,
        "in_studio" => 1,
        "online" => 2,
        "public" => 3,
        _ => 4,
    });

    let note = if let Some(err) = friends_err {
        match categorize_roblox_error(&err) {
            "auth_expired" => "Avatar skin loaded! Roblox returned 401 (expired/missing LYRA_ROBLOSECURITY) — refresh it in-memory for friends & live status.".into(),
            "forbidden" => "Avatar skin loaded! Roblox returned 403 for unauthenticated or blocked friends lookup — export LYRA_ROBLOSECURITY (in-memory only) for friends & live status.".into(),
            "rate_limited" => "Avatar skin loaded, but Roblox rate-limited friends lookup (429). Try again shortly.".into(),
            "timeout" => "Avatar skin loaded, but friends lookup timed out. Check your connection and retry.".into(),
            "network" => "Avatar skin loaded, but friends lookup hit a network error. Check your connection.".into(),
            _ => format!("Avatar skin loaded; friends lookup failed ({err})."),
        }
    } else if let Some(err) = presence_err {
        match categorize_roblox_error(&err) {
            "auth_expired" => "Friends loaded, but LYRA_ROBLOSECURITY expired or was rejected (401).".into(),
            "forbidden" => "Friends loaded, but live presence returned 403 (unauthenticated or blocked).".into(),
            "rate_limited" => "Friends loaded, but live presence was rate-limited (429). Try again shortly.".into(),
            "timeout" => "Friends loaded, but live presence lookup timed out.".into(),
            "network" => "Friends loaded, but live presence hit a network error.".into(),
            _ => format!("Friends loaded, but live presence lookup failed (check LYRA_ROBLOSECURITY): {err}"),
        }
    } else if presence_authenticated {
        "Live friend presence enabled via LYRA_ROBLOSECURITY (in-memory only).".into()
    } else {
        "Showing friends & avatars in public mode. Export LYRA_ROBLOSECURITY in your shell for live in-game status.".into()
    };

    Ok(ProfileBundle {
        user: RobloxUser {
            id,
            name,
            display_name,
            avatar_path,
        },
        friends,
        presence_authenticated,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdn_host_validation() {
        assert!(is_allowed_cdn_url("https://rbxcdn.com/foo.png"));
        assert!(is_allowed_cdn_url("https://tr.rbxcdn.com/abc/420/420/Avatar/Png"));
        assert!(is_allowed_cdn_url("https://TR.RBXCDN.COM/foo.png"));
        assert!(is_allowed_cdn_url("https://t0.rbxcdn.com/foo.png"));
        assert!(!is_allowed_cdn_url("http://tr.rbxcdn.com/foo.png"));
        assert!(!is_allowed_cdn_url("https://"));
        assert!(!is_allowed_cdn_url("https:///foo.png"));
        assert!(!is_allowed_cdn_url("https://.rbxcdn.com/foo.png"));
        assert!(!is_allowed_cdn_url("https://tr.rbxcdn.com./foo.png"));
        assert!(!is_allowed_cdn_url("https://tr..rbxcdn.com/foo.png"));
        assert!(!is_allowed_cdn_url("https://evil-rbxcdn.com/foo.png"));
        assert!(!is_allowed_cdn_url("https://rbxcdn.com.evil.org/foo.png"));
        assert!(!is_allowed_cdn_url("https://evil.com@tr.rbxcdn.com/foo.png"));
        assert!(!is_allowed_cdn_url("https://tr.rbxcdn.com%40evil.com/foo.png"));
        assert!(!is_allowed_cdn_url("https://evil.com\\tr.rbxcdn.com/foo.png"));
        assert!(!is_allowed_cdn_url("https://tr.rbxcdn.com:8443/foo.png"));
        assert!(!is_allowed_cdn_url("https://evil.com?x=tr.rbxcdn.com"));
        assert!(!is_allowed_cdn_url("https://evil.com#tr.rbxcdn.com"));
    }

    #[test]
    fn error_categorization() {
        assert_eq!(
            categorize_roblox_error("Request failed for https://friends.roblox.com/v1/users/1/friends: curl: (22) The requested URL returned error: 401"),
            "auth_expired"
        );
        assert_eq!(
            categorize_roblox_error("Request failed for https://friends.roblox.com/v1/users/403/friends: curl: (22) The requested URL returned error: 429"),
            "rate_limited"
        );
        assert_eq!(
            categorize_roblox_error("curl: (22) The requested URL returned error: 403"),
            "forbidden"
        );
        assert_eq!(
            categorize_roblox_error("Request failed for https://friends.roblox.com/v1/users/403/friends: curl: (28) Operation timed out after 8000 ms"),
            "timeout"
        );
        assert_eq!(
            categorize_roblox_error("Request failed for https://users.roblox.com/v1/usernames/users: curl: (6) Could not resolve host: users.roblox.com"),
            "network"
        );
        assert_eq!(
            categorize_roblox_error("curl: (7) Failed to connect to users.roblox.com port 443"),
            "network"
        );
        assert_eq!(
            categorize_roblox_error("curl: (22) The requested URL returned error: 500"),
            "other"
        );
    }

    #[test]
    fn thumbnail_url_extraction() {
        let completed = json!({
            "targetId": 1,
            "state": "Completed",
            "imageUrl": "https://tr.rbxcdn.com/avatar.png"
        });
        assert_eq!(
            extract_thumbnail_url(&completed),
            Ok(Some("https://tr.rbxcdn.com/avatar.png"))
        );

        let pending = json!({ "targetId": 1, "state": "Pending", "imageUrl": "" });
        assert_eq!(extract_thumbnail_url(&pending), Ok(None));

        let blocked = json!({
            "targetId": 1,
            "state": "Blocked",
            "imageUrl": "https://tr.rbxcdn.com/blocked.png"
        });
        assert_eq!(extract_thumbnail_url(&blocked), Err("blocked"));

        let missing = json!({ "targetId": 1, "state": "Completed", "imageUrl": "" });
        assert_eq!(extract_thumbnail_url(&missing), Err("unavailable"));
    }
}
