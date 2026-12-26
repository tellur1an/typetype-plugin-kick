//! Kick JSON API response structures and timestamp parsing.

use serde::{Deserialize, Deserializer};

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ChannelV2 {
    pub verified: Option<serde_json::Value>,
    #[serde(deserialize_with = "de_u64")]
    pub id: u64,
    pub slug: String,
    pub playback_url: Option<String>,
    #[serde(deserialize_with = "de_i64")]
    pub followers_count: i64,
    pub banner_image: Option<ImageUrl>,
    pub user: Option<ChannelUser>,
    pub livestream: Option<ChannelLivestream>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ImageUrl {
    pub url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ChannelUser {
    pub username: String,
    #[serde(alias = "profilePic", alias = "profilepic")]
    pub profile_pic: Option<String>,
    pub bio: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ChannelLivestream {
    #[serde(deserialize_with = "de_u64")]
    pub id: u64,
    pub session_title: String,
    pub created_at: Option<String>,
    pub start_time: Option<String>,
    #[serde(deserialize_with = "de_i64")]
    pub viewer_count: i64,
    pub is_live: bool,
    pub thumbnail: Option<ThumbnailObj>,
    pub categories: Vec<CategoryObj>,
    pub tags: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ThumbnailObj {
    #[serde(alias = "url")]
    pub src: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CategoryObj {
    pub name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LivestreamsEnvelope {
    pub data: LivestreamsData,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct LivestreamsData {
    pub livestreams: Vec<WebLivestream>,
    pub pagination: Option<WebPagination>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct WebPagination {
    pub next_cursor: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct WebLivestream {
    pub title: String,
    pub viewer_count: i64,
    pub start_time: Option<String>,
    pub thumbnail: Option<ThumbnailObj>,
    pub channel: WebChannelRef,
    pub category: Option<CategoryObj>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct WebChannelRef {
    pub id: u64,
    pub slug: String,
    pub username: String,
    pub profile_pic: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ChannelVideosEnvelope {
    pub data: Vec<WebVideo>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct WebVideo {
    pub id: String,
    pub title: String,
    pub duration: i64,
    pub viewer_count: i64,
    pub start_time: Option<String>,
    pub is_live: bool,
    pub status: String,
    pub thumbnail: Option<ThumbnailObj>,
    pub channel: WebChannelRef,
    pub category: Option<CategoryObj>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct VodPlaybackResponse {
    pub playback_url: Option<PlaybackUrls>,
    pub video_session: Option<VideoSession>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PlaybackUrls {
    pub vod: Option<String>,
    pub live: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct VideoSession {
    pub creator_id: Option<String>,
    pub video_title: Option<String>,
    pub video_duration: i64,
    pub video_content_type: Option<String>,
    pub video_series: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ClipEnvelope {
    pub clip: Option<ClipV2>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ClipPage {
    pub clips: Vec<ClipV2>,
    #[serde(rename = "nextCursor")]
    pub next_cursor: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ClipV2 {
    pub privacy: String,
    pub id: String,
    pub title: String,
    pub clip_url: Option<String>,
    pub video_url: Option<String>,
    pub playback_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration: i64,
    pub views: i64,
    pub view_count: i64,
    pub likes: i64,
    pub likes_count: i64,
    pub created_at: Option<String>,
    pub category: Option<CategoryObj>,
    pub channel: Option<ClipChannel>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ClipChannel {
    pub slug: String,
    pub username: String,
    pub profile_picture: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SearchResponse {
    pub channels: Vec<SearchChannel>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SearchChannel {
    pub verified: Option<serde_json::Value>,
    #[serde(deserialize_with = "de_u64")]
    pub id: u64,
    pub slug: String,
    #[serde(rename = "isLive", alias = "is_live")]
    pub is_live: bool,
    #[serde(deserialize_with = "de_i64")]
    pub followers_count: i64,
    pub user: Option<ChannelUser>,
}

fn de_i64<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumOrStr {
        Int(i64),
        Uint(u64),
        Str(String),
        Null,
    }
    match Option::<NumOrStr>::deserialize(d)? {
        Some(NumOrStr::Int(n)) => Ok(n),
        Some(NumOrStr::Uint(n)) => Ok(i64::try_from(n).unwrap_or(i64::MAX)),
        Some(NumOrStr::Str(s)) => Ok(s.trim().parse::<i64>().unwrap_or(0)),
        Some(NumOrStr::Null) | None => Ok(0),
    }
}

fn de_u64<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum NumOrStr {
        Uint(u64),
        Int(i64),
        Str(String),
        Null,
    }
    match Option::<NumOrStr>::deserialize(d)? {
        Some(NumOrStr::Uint(n)) => Ok(n),
        Some(NumOrStr::Int(n)) => Ok(u64::try_from(n).unwrap_or(0)),
        Some(NumOrStr::Str(s)) => Ok(s.trim().parse::<u64>().unwrap_or(0)),
        Some(NumOrStr::Null) | None => Ok(0),
    }
}

/// Parses UTC ISO-8601 (`2026-12-06T23:39:24Z`) or SQL (`2026-12-06 23:39:24`) timestamps to Unix milliseconds.
pub fn parse_timestamp(s: &str) -> i64 {
    let b = s.as_bytes();
    if b.len() < 19 || !b.is_ascii() {
        return 0;
    }
    let Some(year) = parse_i64(&s[0..4]) else {
        return 0;
    };
    let Some(month) = parse_i64(&s[5..7]) else {
        return 0;
    };
    let Some(day) = parse_i64(&s[8..10]) else {
        return 0;
    };
    let Some(hour) = parse_i64(&s[11..13]) else {
        return 0;
    };
    let Some(min) = parse_i64(&s[14..16]) else {
        return 0;
    };
    let Some(sec) = parse_i64(&s[17..19]) else {
        return 0;
    };
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return 0;
    }
    let days = days_from_civil(year, month, day);
    (days * 86_400 + hour * 3_600 + min * 60 + sec) * 1_000
}

fn parse_i64(s: &str) -> Option<i64> {
    s.parse::<i64>().ok()
}

/// Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso_and_sql_timestamps() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), 0);
        assert_eq!(parse_timestamp("2026-12-06T23:39:24Z"), 1_796_600_364_000);
        assert_eq!(parse_timestamp("2026-12-06 23:39:24"), 1_796_600_364_000);
        assert_eq!(parse_timestamp("0001-01-01T00:00:00Z"), 0);
        assert_eq!(parse_timestamp("invalid"), 0);
    }
}
