//! URL parsing and canonical links for Kick.

pub const HOST: &str = "kick.com";
pub const WEB_API_HOST: &str = "web.kick.com";

const RESERVED_SLUGS: &[&str] = &[
    "about",
    "api",
    "auth",
    "browse",
    "categories",
    "dashboard",
    "following",
    "privacy",
    "search",
    "settings",
    "subscriptions",
    "terms",
    "transactions",
    "video",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KickTarget {
    Live { slug: String },
    Vod { slug: String, id: String },
    Clip { slug: String, id: String },
    Channel { slug: String },
}

pub fn channel_url(slug: &str) -> String {
    format!("https://{HOST}/{slug}")
}

pub fn live_url(slug: &str) -> String {
    format!("https://{HOST}/{slug}/live")
}

pub fn vod_url(slug: &str, id: &str) -> String {
    format!("https://{HOST}/{slug}/videos/{id}")
}

pub fn clip_url(slug: &str, id: &str) -> String {
    format!("https://{HOST}/{slug}/clips/{id}")
}

pub fn resolve_kind(url: &str) -> &'static str {
    match parse_url(url) {
        Some(KickTarget::Live { .. } | KickTarget::Vod { .. } | KickTarget::Clip { .. }) => "video",
        Some(KickTarget::Channel { .. }) => "channel",
        None => "unknown",
    }
}

pub fn parse_url(raw: &str) -> Option<KickTarget> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;

    let (authority, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    let host = authority
        .split('@')
        .next_back()
        .unwrap_or(authority)
        .split(':')
        .next()
        .unwrap_or(authority)
        .to_ascii_lowercase();

    if host != HOST && host != "www.kick.com" {
        return None;
    }

    let before_frag = path_and_query.split('#').next().unwrap_or("");
    let (path, query) = match before_frag.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (before_frag, None),
    };

    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let slug = *segments.first()?;
    if !is_valid_slug(slug) || RESERVED_SLUGS.contains(&slug.to_ascii_lowercase().as_str()) {
        return None;
    }

    // Handle ?clip=clip_... query parameter form
    if let Some(q) = query
        && let Some(clip_id) = query_param(q, "clip")
        && is_valid_id(clip_id)
    {
        return Some(KickTarget::Clip {
            slug: slug.to_string(),
            id: clip_id.to_string(),
        });
    }

    match segments.as_slice() {
        [s] => Some(KickTarget::Channel { slug: (*s).to_string() }),
        [s, "live"] => Some(KickTarget::Live { slug: (*s).to_string() }),
        [s, "videos"] | [s, "clips"] | [s, "about"] => Some(KickTarget::Channel { slug: (*s).to_string() }),
        [s, "videos", id] if is_valid_id(id) => Some(KickTarget::Vod {
            slug: (*s).to_string(),
            id: (*id).to_string(),
        }),
        [s, "clips", id] if is_valid_id(id) => Some(KickTarget::Clip {
            slug: (*s).to_string(),
            id: (*id).to_string(),
        }),
        _ => None,
    }
}

pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(hex_digit(b >> 4));
            out.push(hex_digit(b & 0x0f));
        }
    }
    out
}

fn hex_digit(v: u8) -> char {
    match v {
        0..=9 => (b'0' + v) as char,
        _ => (b'A' + (v - 10)) as char,
    }
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
            && !v.is_empty()
        {
            return Some(v);
        }
    }
    None
}

fn is_valid_slug(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_valid_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_channel_live_vod_and_clip_urls() {
        assert_eq!(
            parse_url("https://kick.com/xqc"),
            Some(KickTarget::Channel { slug: "xqc".into() })
        );
        assert_eq!(
            parse_url("https://www.kick.com/xqc/live"),
            Some(KickTarget::Live { slug: "xqc".into() })
        );
        assert_eq!(
            parse_url("https://kick.com/xqc/videos/01a24db9-fbe0-74dd-9cbf-b0f7d4fc49ad"),
            Some(KickTarget::Vod {
                slug: "xqc".into(),
                id: "01a24db9-fbe0-74dd-9cbf-b0f7d4fc49ad".into(),
            })
        );
        assert_eq!(
            parse_url("https://kick.com/xqc/clips/clip_01M97X62JNN10J9DKRSM00BB7A"),
            Some(KickTarget::Clip {
                slug: "xqc".into(),
                id: "clip_01M97X62JNN10J9DKRSM00BB7A".into(),
            })
        );
        assert_eq!(
            parse_url("https://kick.com/xqc?clip=clip_01M97X62JNN10J9DKRSM00BB7A"),
            Some(KickTarget::Clip {
                slug: "xqc".into(),
                id: "clip_01M97X62JNN10J9DKRSM00BB7A".into(),
            })
        );
        assert_eq!(parse_url("https://kick.com/categories/games"), None);
        assert_eq!(parse_url("https://example.com/xqc"), None);
    }

    #[test]
    fn resolves_kinds() {
        assert_eq!(resolve_kind("https://kick.com/xqc"), "channel");
        assert_eq!(resolve_kind("https://kick.com/xqc/live"), "video");
        assert_eq!(resolve_kind("https://kick.com/xqc/videos/abc-123"), "video");
        assert_eq!(resolve_kind("https://kick.com/xqc/clips/clip_1"), "video");
        assert_eq!(resolve_kind("https://kick.com/browse"), "unknown");
    }

    #[test]
    fn percent_encodes_query_strings() {
        assert_eq!(percent_encode("just chatting!"), "just%20chatting%21");
        assert_eq!(percent_encode("xqc_1-2"), "xqc_1-2");
    }
}
