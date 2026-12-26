//! Kick service implementation for TypeType.

use crate::api::{
    ChannelV2, ChannelVideosEnvelope, ClipEnvelope, ClipPage, ClipV2, LivestreamsEnvelope, SearchResponse,
    VodPlaybackResponse, WebLivestream, WebVideo, parse_timestamp,
};
use crate::links::{
    HOST, KickTarget, WEB_API_HOST, channel_url, clip_url, live_url, parse_url, percent_encode, resolve_kind, vod_url,
};
use crate::protocol::{
    BAD_INPUT, BLOCKED, Channel, ChannelItem, NOT_FOUND, Report, SearchPage, Streams, UNAVAILABLE, Video, VideoItem,
};

const TRENDING_LIMIT: usize = 24;
const SEARCH_CHANNELS: usize = 4;
const BATCH_TIMEOUT_MS: u32 = 5_000;
const PLAYBACK_REQUEST_BODY: &str =
    r#"{"video_player":{"player":{}},"video_session":{},"user_session":{"non_personalised_ads":true}}"#;

pub trait Http {
    fn get(&self, url: &str) -> Result<String, Report>;
    fn post_json(&self, url: &str, body: &str) -> Result<String, Report>;
    fn get_all(&self, urls: &[String], timeout_ms: u32) -> Vec<Result<String, Report>>;
}

pub struct Service<H> {
    pub http: H,
}

impl<H: Http> Service<H> {
    pub fn resolve(&self, url: &str) -> &'static str {
        resolve_kind(url)
    }

    pub fn trending(&self, page: &str) -> Result<SearchPage, Report> {
        let mut url =
            format!("https://{WEB_API_HOST}/api/v1/livestreams?limit={TRENDING_LIMIT}&sort=viewer_count_desc");
        let cursor = page.trim();
        if !cursor.is_empty() {
            url.push_str("&after=");
            url.push_str(&percent_encode(cursor));
        }

        let body = self.http.get(&url)?;
        let env: LivestreamsEnvelope = decode(&url, &body)?;
        let items = env
            .data
            .livestreams
            .into_iter()
            .filter(|s| !s.channel.slug.is_empty())
            .map(map_web_livestream)
            .collect();
        let next_page = env.data.pagination.and_then(|p| p.next_cursor).unwrap_or_default();
        Ok(SearchPage {
            items,
            next_page,
            ..Default::default()
        })
    }

    pub fn search(&self, query: &str, page: &str) -> Result<SearchPage, Report> {
        let query = query.trim();
        if query.is_empty() {
            return Err(Report::new(BAD_INPUT, "empty query"));
        }
        let offset = if page.is_empty() {
            0
        } else {
            page.parse::<usize>()
                .ok()
                .filter(|n| *n > 0 && n.is_multiple_of(SEARCH_CHANNELS))
                .ok_or_else(|| Report::new(BAD_INPUT, "invalid search page"))?
        };

        let url = format!("https://{HOST}/api/search?searched_word={}", percent_encode(query));
        let body = self.http.get(&url)?;
        let res: SearchResponse = decode(&url, &body)?;

        let mut items = Vec::new();
        let mut channels = Vec::new();
        let mut vod_channels = Vec::new();

        let mut seen = std::collections::HashSet::new();
        let matches: Vec<_> = res
            .channels
            .iter()
            .filter(|c| !c.slug.is_empty() && seen.insert(c.slug.to_ascii_lowercase()))
            .collect();
        let mut next_page = String::new();
        for ch in matches.into_iter().skip(offset) {
            if channels.len() == SEARCH_CHANNELS {
                next_page = (offset + SEARCH_CHANNELS).to_string();
                break;
            }

            let username = ch
                .user
                .as_ref()
                .map(|u| u.username.as_str())
                .filter(|u| !u.is_empty())
                .unwrap_or(&ch.slug);
            let avatar = ch.user.as_ref().and_then(|u| u.profile_pic.clone()).unwrap_or_default();
            channels.push(ChannelItem {
                url: channel_url(&ch.slug),
                name: username.to_owned(),
                avatar_url: avatar.clone(),
                subscriber_count: ch.followers_count,
                description: ch.user.as_ref().and_then(|u| u.bio.clone()).unwrap_or_default(),
                verified: is_verified(ch.verified.as_ref()),
            });
            if ch.is_live {
                items.push(VideoItem {
                    url: live_url(&ch.slug),
                    title: format!("{username} (Live)"),
                    thumbnail_url: format!(
                        "https://{WEB_API_HOST}/api/v1/channels/{}/thumbnail.jpeg?height=720",
                        ch.id
                    ),
                    uploader_name: username.to_string(),
                    uploader_url: channel_url(&ch.slug),
                    uploader_avatar_url: avatar,
                    is_live: true,
                    ..Default::default()
                });
            }
            if ch.id > 0 {
                vod_channels.push(ch);
            }
        }

        // Include recent public VODs from top matching channels so offline channels remain searchable.
        if !vod_channels.is_empty() {
            let mut urls: Vec<String> = vod_channels
                .iter()
                .map(|ch| format!("https://{WEB_API_HOST}/api/v1/channels/{}/videos", ch.id))
                .collect();
            // Four creators leave room for four concurrent live lookups in one host batch.
            let live_channels: Vec<_> = vod_channels.iter().copied().filter(|ch| ch.is_live).collect();
            urls.extend(
                live_channels
                    .iter()
                    .map(|ch| format!("https://{HOST}/api/v2/channels/{}", percent_encode(&ch.slug))),
            );
            let mut responses = self.http.get_all(&urls, BATCH_TIMEOUT_MS).into_iter();
            for ((req_url, ch), resp) in urls.iter().zip(vod_channels).zip(&mut responses) {
                if let Ok(text) = resp
                    && let Ok(env) = decode::<ChannelVideosEnvelope>(req_url, &text)
                {
                    for v in env
                        .data
                        .into_iter()
                        .filter(is_public_vod)
                        .filter(|v| v.channel.slug.eq_ignore_ascii_case(&ch.slug))
                        .take(6)
                    {
                        items.push(map_web_video(
                            v,
                            ch.user.as_ref().and_then(|u| u.profile_pic.as_deref()),
                        ));
                    }
                }
            }
            for (ch, response) in live_channels.into_iter().zip(responses) {
                if let Ok(body) = response
                    && let Ok(profile) = serde_json::from_str::<ChannelV2>(&body)
                    && profile.id == ch.id
                    && profile.slug.eq_ignore_ascii_case(&ch.slug)
                    && let Some(ls) = profile.livestream.filter(|l| l.is_live)
                    && let Some(item) = items.iter_mut().find(|v| v.url == live_url(&ch.slug))
                {
                    if !ls.session_title.trim().is_empty() {
                        item.title = ls.session_title;
                    }
                    item.view_count = ls.viewer_count;
                    item.published_at = ls
                        .start_time
                        .or(ls.created_at)
                        .as_deref()
                        .map(parse_timestamp)
                        .unwrap_or_default();
                    item.short_description = ls.categories.first().map(|c| c.name.clone()).unwrap_or_default();
                    if let Some(thumbnail) = ls.thumbnail.and_then(|t| t.src).filter(|s| !s.is_empty()) {
                        item.thumbnail_url = thumbnail;
                    }
                }
            }
        }

        Ok(SearchPage {
            channels,
            items,
            next_page,
        })
    }

    pub fn channel(&self, url: &str, page: &str) -> Result<Channel, Report> {
        let slug = match parse_url(url) {
            Some(
                KickTarget::Channel { slug }
                | KickTarget::Live { slug }
                | KickTarget::Vod { slug, .. }
                | KickTarget::Clip { slug, .. },
            ) => slug,
            None => return Err(Report::new(BAD_INPUT, format!("not a kick URL: {url}"))),
        };

        let ch_url = format!("https://{HOST}/api/v2/channels/{}", percent_encode(&slug));
        let body = self.http.get(&ch_url)?;
        let ch: ChannelV2 = decode(&ch_url, &body)?;
        if ch.slug.is_empty() {
            return Err(Report::new(NOT_FOUND, format!("channel not found: {slug}")));
        }

        let name = ch
            .user
            .as_ref()
            .map(|u| u.username.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ch.slug.clone());
        let avatar_url = ch.user.as_ref().and_then(|u| u.profile_pic.clone()).unwrap_or_default();
        let description = ch.user.as_ref().and_then(|u| u.bio.clone()).unwrap_or_default();
        let banner_url = ch.banner_image.map(|b| b.url).unwrap_or_default();

        let mut videos = Vec::new();
        if page.is_empty()
            && let Some(ls) = &ch.livestream
            && ls.is_live
        {
            let thumb = ls
                .thumbnail
                .as_ref()
                .and_then(|t| t.src.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    format!(
                        "https://{WEB_API_HOST}/api/v1/channels/{}/thumbnail.jpeg?height=720",
                        ch.id
                    )
                });
            videos.push(VideoItem {
                url: live_url(&ch.slug),
                title: if ls.session_title.is_empty() {
                    format!("{name} (Live)")
                } else {
                    ls.session_title.clone()
                },
                thumbnail_url: thumb,
                uploader_name: name.clone(),
                uploader_url: channel_url(&ch.slug),
                uploader_avatar_url: avatar_url.clone(),
                view_count: ls.viewer_count,
                published_at: ls
                    .start_time
                    .as_deref()
                    .or(ls.created_at.as_deref())
                    .map(parse_timestamp)
                    .unwrap_or(0),
                is_live: true,
                short_description: ls.categories.first().map(|c| c.name.clone()).unwrap_or_default(),
                ..Default::default()
            });
        }

        let mut urls = vec![clips_url(&ch.slug, page)];
        if page.is_empty() && ch.id > 0 {
            urls.push(format!("https://{WEB_API_HOST}/api/v1/channels/{}/videos", ch.id));
        }
        let mut responses = self.http.get_all(&urls, BATCH_TIMEOUT_MS).into_iter();
        let clips = responses
            .next()
            .ok_or_else(|| Report::new(UNAVAILABLE, "missing clip response"))?
            .and_then(|body| clip_page(&body, &ch.slug, page));
        if let Some(Ok(body)) = responses.next()
            && let Ok(env) = serde_json::from_str::<ChannelVideosEnvelope>(&body)
        {
            videos.extend(
                env.data
                    .into_iter()
                    .filter(is_public_vod)
                    .filter(|v| v.channel.slug.eq_ignore_ascii_case(&ch.slug))
                    .map(|v| map_web_video(v, Some(&avatar_url))),
            );
            videos.sort_by_key(|v| std::cmp::Reverse((v.is_live, v.published_at)));
        }
        let mut next_page = String::new();
        match clips {
            Ok(result) => {
                if videos.len() + result.items.len() <= 100 {
                    videos.extend(result.items);
                    next_page = result.next_page;
                } else if page.is_empty() {
                    videos.truncate(100);
                    next_page = "clips".to_string();
                }
            }
            Err(e) if !page.is_empty() => return Err(e),
            Err(_) => {}
        }

        Ok(Channel {
            verified: is_verified(ch.verified.as_ref()),
            url: channel_url(&ch.slug),
            name,
            avatar_url,
            description,
            subscriber_count: ch.followers_count,
            banner_url,
            videos,
            next_page,
        })
    }

    pub fn video(&self, url: &str) -> Result<Video, Report> {
        match parse_url(url) {
            Some(KickTarget::Vod { slug, id }) => self.vod(&slug, &id),
            Some(KickTarget::Clip { slug, id }) => self.clip(&slug, &id),
            Some(KickTarget::Live { slug } | KickTarget::Channel { slug }) => self.live(&slug),
            None => Err(Report::new(BAD_INPUT, format!("not a kick URL: {url}"))),
        }
    }

    fn live(&self, slug: &str) -> Result<Video, Report> {
        let ch_url = format!("https://{HOST}/api/v2/channels/{}", percent_encode(slug));
        let body = self.http.get(&ch_url)?;
        let ch: ChannelV2 = decode(&ch_url, &body)?;
        if ch.slug.is_empty() {
            return Err(Report::new(NOT_FOUND, format!("channel not found: {slug}")));
        }

        let ls = ch
            .livestream
            .filter(|l| l.is_live)
            .ok_or_else(|| Report::new(NOT_FOUND, format!("channel {slug} is offline")))?;

        let hls = ch
            .playback_url
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Report::new(NOT_FOUND, format!("no playback URL for {slug}")))?;

        let name = ch
            .user
            .as_ref()
            .map(|u| u.username.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ch.slug.clone());
        let avatar_url = ch.user.as_ref().and_then(|u| u.profile_pic.clone()).unwrap_or_default();
        let thumbnail_url = ls
            .thumbnail
            .and_then(|t| t.src)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "https://{WEB_API_HOST}/api/v1/channels/{}/thumbnail.jpeg?height=720",
                    ch.id
                )
            });
        let category = ls.categories.first().map(|c| c.name.clone()).unwrap_or_default();

        let mut related = Vec::new();
        let url = format!("https://{WEB_API_HOST}/api/v1/channels/{}/videos", ch.id);
        if let Some(Ok(body)) = self.http.get_all(&[url], 2000).pop()
            && let Ok(env) = serde_json::from_str::<ChannelVideosEnvelope>(&body)
        {
            related = env
                .data
                .into_iter()
                .filter(is_public_vod)
                .filter(|v| v.channel.slug.eq_ignore_ascii_case(&ch.slug))
                .take(12)
                .map(|v| map_web_video(v, Some(&avatar_url)))
                .collect();
        }
        Ok(Video {
            related,
            item: VideoItem {
                url: live_url(&ch.slug),
                title: if ls.session_title.is_empty() {
                    format!("{name} (Live)")
                } else {
                    ls.session_title
                },
                thumbnail_url,
                uploader_name: name,
                uploader_url: channel_url(&ch.slug),
                uploader_avatar_url: avatar_url,
                duration_seconds: 0,
                view_count: ls.viewer_count,
                published_at: ls
                    .start_time
                    .as_deref()
                    .or(ls.created_at.as_deref())
                    .map(parse_timestamp)
                    .unwrap_or(0),
                is_live: true,
                short_description: category.clone(),
            },
            tags: ls.tags,
            category,
            streams: Streams {
                hls,
                ..Default::default()
            },
            ..Default::default()
        })
    }

    fn vod(&self, slug: &str, id: &str) -> Result<Video, Report> {
        let pb_url = format!("https://{WEB_API_HOST}/api/v1/stream/{}/playback", percent_encode(id));
        let body = self.http.post_json(&pb_url, PLAYBACK_REQUEST_BODY)?;
        let pb: VodPlaybackResponse = decode(&pb_url, &body)?;

        let hls = pb
            .playback_url
            .and_then(|p| p.vod.filter(|s| !s.is_empty()).or(p.live))
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Report::new(BLOCKED, format!("no playable VOD stream for {id}")))?;

        let session = pb.video_session.unwrap_or_default();
        let creator_id = session.creator_id.as_deref().unwrap_or_default();

        // The VOD list omits profile pictures. Fetch the profile alongside it
        // and only attach metadata from the channel that owns this recording.
        let mut urls = vec![format!("https://{HOST}/api/v2/channels/{}", percent_encode(slug))];
        if !creator_id.is_empty() {
            urls.push(format!(
                "https://{WEB_API_HOST}/api/v1/channels/{}/videos",
                percent_encode(creator_id)
            ));
        }
        let mut responses = self.http.get_all(&urls, 2500).into_iter();
        let profile = responses
            .next()
            .and_then(Result::ok)
            .and_then(|body| serde_json::from_str::<ChannelV2>(&body).ok())
            .filter(|c| c.slug.eq_ignore_ascii_case(slug) && (creator_id.is_empty() || c.id.to_string() == creator_id));
        let avatar = profile.and_then(|c| c.user).and_then(|u| u.profile_pic);
        let mut meta = None;
        let mut related = Vec::new();
        if let Some(Ok(body)) = responses.next()
            && let Ok(env) = serde_json::from_str::<ChannelVideosEnvelope>(&body)
        {
            for v in env.data.into_iter().filter(is_public_vod) {
                if !v.channel.slug.eq_ignore_ascii_case(slug) {
                    continue;
                }
                if v.id == id {
                    meta = Some(v);
                } else if related.len() < 12 {
                    related.push(map_web_video(v, avatar.as_deref()));
                }
            }
        }

        let (item, category) = match meta {
            Some(v) => {
                let cat = v.category.as_ref().map(|c| c.name.clone()).unwrap_or_default();
                (map_web_video(v, avatar.as_deref()), cat)
            }
            None => {
                let uploader = session
                    .video_series
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| slug.to_string());
                let cat = session.video_content_type.unwrap_or_default();
                (
                    VideoItem {
                        url: vod_url(slug, id),
                        title: session
                            .video_title
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| format!("{uploader} VOD")),
                        uploader_name: uploader,
                        uploader_avatar_url: avatar.unwrap_or_default(),
                        uploader_url: channel_url(slug),
                        duration_seconds: session.video_duration,
                        short_description: cat.clone(),
                        ..Default::default()
                    },
                    cat,
                )
            }
        };

        Ok(Video {
            item,
            related,
            category,
            streams: Streams {
                hls,
                ..Default::default()
            },
            ..Default::default()
        })
    }

    fn clip(&self, slug: &str, id: &str) -> Result<Video, Report> {
        let api_url = format!("https://{HOST}/api/v2/clips/{}", percent_encode(id));
        let body = self.http.get(&api_url)?;
        let env: ClipEnvelope = decode(&api_url, &body)?;
        let clip = env
            .clip
            .ok_or_else(|| Report::new(NOT_FOUND, format!("clip not found: {id}")))?;

        if !clip.privacy.is_empty() && clip.privacy != "public" {
            return Err(Report::new(BLOCKED, "clip is not public"));
        }
        let mut clip = clip;
        let hls = clip
            .video_url
            .take()
            .filter(|s| !s.is_empty())
            .or(clip.clip_url.take().filter(|s| !s.is_empty()))
            .or(clip.playback_url.take().filter(|s| !s.is_empty()))
            .ok_or_else(|| Report::new(NOT_FOUND, format!("no stream URL for clip {id}")))?;

        let likes = clip.likes.max(clip.likes_count);
        let owner = clip
            .channel
            .as_ref()
            .map(|c| c.slug.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(slug);
        let related = self
            .http
            .get_all(&[clips_url(owner, "")], 2000)
            .pop()
            .and_then(Result::ok)
            .and_then(|body| clip_page(&body, owner, "").ok())
            .map(|p| {
                p.items
                    .into_iter()
                    .filter(|v| v.url != clip_url(owner, id))
                    .take(12)
                    .collect()
            })
            .unwrap_or_default();
        let item = map_clip(clip, slug);
        Ok(Video {
            category: item.short_description.clone(),
            item,
            related,
            like_count: likes,
            streams: Streams {
                hls,
                ..Default::default()
            },
            ..Default::default()
        })
    }
}

fn clips_url(slug: &str, page: &str) -> String {
    let mut url = format!(
        "https://{HOST}/api/v2/channels/{}/clips?sort=view&time=all",
        percent_encode(slug)
    );
    if !page.is_empty() && page != "clips" {
        url.push_str("&cursor=");
        url.push_str(&percent_encode(page));
    }
    url
}

fn clip_page(body: &str, slug: &str, page: &str) -> Result<SearchPage, Report> {
    let data: ClipPage = decode(&clips_url(slug, page), body)?;
    let mut seen = std::collections::HashSet::new();
    let items: Vec<_> = data
        .clips
        .into_iter()
        .filter(|c| {
            c.privacy == "public"
                && !c.title.trim().is_empty()
                && !c.id.is_empty()
                && c.channel.as_ref().is_some_and(|ch| ch.slug.eq_ignore_ascii_case(slug))
                && seen.insert(c.id.clone())
        })
        .map(|c| map_clip(c, slug))
        .collect();
    let next_page = data
        .next_cursor
        .filter(|s| !items.is_empty() && s != page && s.len() <= 2000)
        .unwrap_or_default();
    Ok(SearchPage {
        items,
        next_page,
        ..Default::default()
    })
}

fn map_clip(clip: ClipV2, slug: &str) -> VideoItem {
    let ch_slug = clip
        .channel
        .as_ref()
        .map(|c| c.slug.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(slug);
    let uploader_name = clip
        .channel
        .as_ref()
        .map(|c| c.username.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| ch_slug.to_string());
    let uploader_avatar_url = clip
        .channel
        .as_ref()
        .and_then(|c| c.profile_picture.clone())
        .unwrap_or_default();
    let category = clip.category.map(|c| c.name).unwrap_or_default();
    let views = clip.views.max(clip.view_count);
    VideoItem {
        url: clip_url(ch_slug, &clip.id),
        title: clip.title,
        thumbnail_url: clip.thumbnail_url.unwrap_or_default(),
        uploader_name,
        uploader_url: channel_url(ch_slug),
        uploader_avatar_url,
        duration_seconds: clip.duration,
        view_count: views,
        published_at: clip.created_at.as_deref().map(parse_timestamp).unwrap_or(0),
        is_live: false,
        short_description: category.clone(),
    }
}
fn is_verified(value: Option<&serde_json::Value>) -> bool {
    value.is_some_and(|v| v.is_object() || v.as_bool() == Some(true))
}

fn is_public_vod(v: &WebVideo) -> bool {
    !v.is_live && !v.id.is_empty() && !v.channel.slug.is_empty() && (v.status.is_empty() || v.status == "public")
}

fn map_web_livestream(ls: WebLivestream) -> VideoItem {
    let name = if ls.channel.username.is_empty() {
        ls.channel.slug.clone()
    } else {
        ls.channel.username
    };
    VideoItem {
        url: live_url(&ls.channel.slug),
        title: if ls.title.is_empty() {
            format!("{name} (Live)")
        } else {
            ls.title
        },
        thumbnail_url: ls.thumbnail.and_then(|t| t.src).unwrap_or_default(),
        uploader_name: name,
        uploader_url: channel_url(&ls.channel.slug),
        uploader_avatar_url: ls.channel.profile_pic.unwrap_or_default(),
        duration_seconds: 0,
        view_count: ls.viewer_count,
        published_at: ls.start_time.as_deref().map(parse_timestamp).unwrap_or(0),
        is_live: true,
        short_description: ls.category.map(|c| c.name).unwrap_or_default(),
    }
}

fn map_web_video(v: WebVideo, fallback_avatar: Option<&str>) -> VideoItem {
    let name = if v.channel.username.is_empty() {
        v.channel.slug.clone()
    } else {
        v.channel.username
    };
    let avatar = v
        .channel
        .profile_pic
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_avatar.map(str::to_string))
        .unwrap_or_default();
    VideoItem {
        url: vod_url(&v.channel.slug, &v.id),
        title: v.title,
        thumbnail_url: v.thumbnail.and_then(|t| t.src).unwrap_or_default(),
        uploader_name: name,
        uploader_url: channel_url(&v.channel.slug),
        uploader_avatar_url: avatar,
        duration_seconds: v.duration,
        view_count: v.viewer_count,
        published_at: v.start_time.as_deref().map(parse_timestamp).unwrap_or(0),
        is_live: v.is_live,
        short_description: v.category.map(|c| c.name).unwrap_or_default(),
    }
}

fn decode<T: serde::de::DeserializeOwned>(url: &str, body: &str) -> Result<T, Report> {
    serde_json::from_str(body).map_err(|e| Report::new(UNAVAILABLE, format!("{url}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeHttp {
        gets: HashMap<String, String>,
        posts: HashMap<String, String>,
    }

    impl FakeHttp {
        fn new() -> Self {
            Self {
                gets: HashMap::new(),
                posts: HashMap::new(),
            }
        }
        fn on_get(mut self, url: &str, body: &str) -> Self {
            self.gets.insert(url.to_string(), body.to_string());
            self
        }
        fn on_post(mut self, url: &str, body: &str) -> Self {
            self.posts.insert(url.to_string(), body.to_string());
            self
        }
    }

    impl Http for FakeHttp {
        fn get(&self, url: &str) -> Result<String, Report> {
            self.gets
                .get(url)
                .cloned()
                .ok_or_else(|| Report::new(NOT_FOUND, url.to_string()))
        }
        fn post_json(&self, url: &str, _body: &str) -> Result<String, Report> {
            self.posts
                .get(url)
                .cloned()
                .ok_or_else(|| Report::new(NOT_FOUND, url.to_string()))
        }
        fn get_all(&self, urls: &[String], _timeout_ms: u32) -> Vec<Result<String, Report>> {
            urls.iter().map(|u| self.get(u)).collect()
        }
    }

    #[test]
    fn trending_maps_livestreams_and_cursor() {
        let http = FakeHttp::new().on_get(
            "https://web.kick.com/api/v1/livestreams?limit=24&sort=viewer_count_desc",
            r#"{
                "data": {
                    "livestreams": [{
                        "title": "Big Stream",
                        "viewer_count": 1234,
                        "start_time": "2026-12-06T23:39:24Z",
                        "thumbnail": {"src": "https://web.kick.com/thumb.jpeg"},
                        "channel": {"id": 10, "slug": "demo", "username": "Demo", "profile_pic": "https://files.kick.com/av.webp"},
                        "category": {"name": "Just Chatting"}
                    }],
                    "pagination": {"next_cursor": "abc123"}
                }
            }"#,
        );
        let page = Service { http }.trending("").unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].url, "https://kick.com/demo/live");
        assert_eq!(page.items[0].uploader_url, "https://kick.com/demo");
        assert!(page.items[0].is_live);
        assert_eq!(page.next_page, "abc123");
    }

    #[test]
    fn offline_search_keeps_channel_identity_and_only_its_public_recordings() {
        let http = FakeHttp::new()
            .on_get("https://kick.com/api/search?searched_word=demo",
                r#"{"channels":[{"id":7,"slug":"demo","verified":{"id":1},"followers_count":55,"user":{"username":"Demo","profilePic":"https://files.kick.com/icon.webp"}}]}"#)
            .on_get("https://web.kick.com/api/v1/channels/7/videos",
                r#"{"data":[{"id":"one","title":"Recording","channel":{"slug":"demo"}},
                {"id":"two","status":"private","channel":{"slug":"demo"}},
                {"id":"three","channel":{"slug":"other"}}]}"#);
        let page = Service { http }.search("demo", "").unwrap();
        assert_eq!(page.channels.len(), 1);
        assert!(page.channels[0].verified);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].uploader_avatar_url, "https://files.kick.com/icon.webp");
        assert_eq!(page.channels[0].url, page.items[0].uploader_url);
    }

    #[test]
    fn vod_fetches_playback_and_metadata() {
        let http = FakeHttp::new()
            .on_get(
                "https://kick.com/api/v2/channels/xqc",
                r#"{"id":668,"slug":"xqc","user":{"profile_pic":"https://files.kick.com/av.webp"}}"#,
            )
            .on_post(
                "https://web.kick.com/api/v1/stream/vod-1/playback",
                r#"{
                    "playback_url": {"vod": "https://web.kick.com/api/v1/stream/manifest.m3u8?init=tok"},
                    "video_session": {"creator_id": "668", "video_title": "Fallback", "video_duration": 100}
                }"#,
            )
            .on_get(
                "https://web.kick.com/api/v1/channels/668/videos",
                r#"{
                    "data": [{
                        "id": "vod-1",
                        "title": "Real VOD Title",
                        "duration": 3600,
                        "viewer_count": 500,
                        "start_time": "2026-12-06T23:39:24Z",
                        "status": "public",
                        "thumbnail": {"src": "https://web.kick.com/t.jpeg"},
                        "channel": {"id": 668, "slug": "xqc", "username": "xQc"},
                        "category": {"name": "Gaming"}
                    },{"id":"vod-2","title":"Another","channel":{"slug":"xqc"}}]
                }"#,
            );

        let v = Service { http }.video("https://kick.com/xqc/videos/vod-1").unwrap();
        assert_eq!(v.item.title, "Real VOD Title");
        assert_eq!(v.item.uploader_avatar_url, "https://files.kick.com/av.webp");
        assert_eq!(v.related.len(), 1);
        assert_eq!(v.related[0].url, "https://kick.com/xqc/videos/vod-2");
        assert_eq!(v.item.duration_seconds, 3600);
        assert_eq!(v.category, "Gaming");
        assert_eq!(
            v.streams.hls,
            "https://web.kick.com/api/v1/stream/manifest.m3u8?init=tok"
        );
    }

    #[test]
    fn clip_returns_hls_stream() {
        let http = FakeHttp::new().on_get(
            "https://kick.com/api/v2/clips/clip_1",
            r#"{
                "clip": {
                    "id": "clip_1",
                    "title": "Funny clip",
                    "video_url": "https://clips.kick.com/clips/d5/clip_1/master.m3u8",
                    "thumbnail_url": "https://clips.kick.com/clips/d5/clip_1/thumbnail.webp",
                    "duration": 42,
                    "views": 99,
                    "likes": 5,
                    "created_at": "2026-12-07T09:26:33Z",
                    "channel": {"slug": "xqc", "username": "xQc"}
                }
            }"#,
        );
        let v = Service { http }.video("https://kick.com/xqc/clips/clip_1").unwrap();
        assert_eq!(v.item.title, "Funny clip");
        assert_eq!(v.item.duration_seconds, 42);
        assert_eq!(v.like_count, 5);
        assert_eq!(v.streams.hls, "https://clips.kick.com/clips/d5/clip_1/master.m3u8");
    }

    #[test]
    fn offline_live_channel_reports_not_found() {
        let http = FakeHttp::new().on_get(
            "https://kick.com/api/v2/channels/xqc",
            r#"{"id": 668, "slug": "xqc", "playback_url": "https://x.live-video.net/a.m3u8", "livestream": null}"#,
        );
        let err = Service { http }.video("https://kick.com/xqc/live").unwrap_err();
        assert_eq!(err.code, NOT_FOUND);
    }

    #[test]
    fn channel_continues_with_public_clips_only() {
        let http = FakeHttp::new()
            .on_get("https://kick.com/api/v2/channels/demo", r#"{"slug":"demo","id":42}"#)
            .on_get(
                "https://kick.com/api/v2/channels/demo/clips?sort=view&time=all&cursor=a%26b",
                r#"{"nextCursor":"after","clips":[
              {"id":"one","title":"A","channel":{"slug":"demo"},"privacy":"public"},
              {"id":"one","title":"A","channel":{"slug":"demo"},"privacy":"public"},
              {"id":"two","title":"B","channel":{"slug":"other"},"privacy":"public"},
              {"id":"three","title":"C","channel":{"slug":"demo"},"privacy":"private"}
            ]}"#,
            );
        let result = Service { http }.channel("https://kick.com/demo", "a&b").unwrap();
        assert_eq!(result.videos.len(), 1);
        assert_eq!(result.videos[0].url, "https://kick.com/demo/clips/one");
        assert_eq!(result.next_page, "after");
        assert!(
            clip_page(r#"{"clips":[],"nextCursor":"ghost"}"#, "demo", "")
                .unwrap()
                .next_page
                .is_empty()
        );
    }

    #[test]
    fn search_pages_deduplicated_channels_and_enriches_live_cards() {
        let http=FakeHttp::new()
            .on_get("https://kick.com/api/search?searched_word=demo",r#"{"channels":[
              {"slug":"one"},{"slug":"ONE"},{"slug":"two"},{"slug":"three"},{"slug":"four"},{"slug":"five","id":5,"isLive":true}]}"#)
            .on_get("https://kick.com/api/v2/channels/five",r#"{"slug":"five","id":5,"livestream":{"is_live":true,"viewer_count":310,"session_title":"Final round"}}"#);
        let service = Service { http };
        let first = service.search("demo", "").unwrap();
        assert_eq!(first.channels.len(), 4);
        let second = service.search("demo", &first.next_page).unwrap();
        assert_eq!(second.items[0].title, "Final round");
        assert_eq!(second.items[0].view_count, 310);
        assert!(second.next_page.is_empty());
        assert_eq!(service.search("demo", "bad").unwrap_err().code, BAD_INPUT);
    }

    #[test]
    fn search_rejects_empty_query() {
        let err = Service { http: FakeHttp::new() }.search("   ", "").unwrap_err();
        assert_eq!(err.code, BAD_INPUT);
    }
}
