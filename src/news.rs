//! A game's news from Steam: the developers' own announcements and patch
//! notes (no press feeds), in the user's language where they wrote one.
//! The store's events list needs no key; each game's is kept for a few
//! hours.

use std::time::Duration;

use serde_json::Value;

const FRESH: Duration = Duration::from_secs(3 * 3600);
/// How many of a game's latest are asked for.
const COUNT: u32 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub appid: u32,
    pub gid: String,
    pub title: String,
    /// As written: BBCode.
    pub body: String,
    pub time: u64,
    /// Patch notes or an update, not just news.
    pub update: bool,
}

impl News {
    pub fn url(&self) -> String {
        format!(
            "https://store.steampowered.com/news/app/{}/view/{}",
            self.appid, self.gid
        )
    }
}

fn parse(appid: u32, body: &[u8]) -> Option<Vec<News>> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let events = v.get("events")?.as_array()?;
    Some(
        events
            .iter()
            .filter(|e| e.get("hidden").and_then(Value::as_i64).unwrap_or(0) == 0)
            .filter_map(|e| {
                let a = e.get("announcement_body")?;
                let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
                let kind = e.get("event_type").and_then(Value::as_i64).unwrap_or(0);
                Some(News {
                    appid,
                    gid: s(e, "gid")?,
                    title: s(a, "headline").or_else(|| s(e, "event_name"))?,
                    body: s(a, "body").unwrap_or_default(),
                    time: a.get("posttime").and_then(Value::as_u64)?,
                    // Small, regular and major updates.
                    update: (12..=14).contains(&kind),
                })
            })
            .collect(),
    )
}

/// The game's latest, from the cache while fresh (and when offline).
pub fn of(appid: u32, lang: &str) -> Vec<News> {
    let file = crate::net::cache_dir().join(format!("news/{appid}-{lang}.json"));
    let fresh = std::fs::metadata(&file)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|a| a < FRESH);
    let cached = || std::fs::read(&file).ok();
    let body = if fresh {
        cached()
    } else {
        let url = format!(
            "https://store.steampowered.com/events/ajaxgetpartnereventspageable/\
             ?clan_accountid=0&appid={appid}&offset=0&count={COUNT}&l={lang}"
        );
        match crate::net::get(&url) {
            Ok(b) if parse(appid, &b).is_some() => {
                if let Some(d) = file.parent() {
                    let _ = std::fs::create_dir_all(d);
                    let _ = std::fs::write(&file, &b);
                }
                Some(b)
            }
            _ => cached(),
        }
    };
    body.and_then(|b| parse(appid, &b)).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Head(String),
    Bullet(String),
    Text(String),
}

const TAGS: &[&str] = &[
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "b",
    "i",
    "u",
    "s",
    "strike",
    "url",
    "list",
    "olist",
    "*",
    "img",
    "previewyoutube",
    "table",
    "tr",
    "td",
    "th",
    "quote",
    "code",
    "hr",
    "spoiler",
    "noparse",
    "dynamiclink",
    "video",
    "carousel",
    "color",
    "expand",
    "c",
    "center",
];

/// The BBCode as headings, bullets and paragraphs; pictures and videos
/// left out.
pub fn blocks(text: &str) -> Vec<Block> {
    struct Out {
        all: Vec<Block>,
        line: String,
        head: bool,
        bullet: bool,
    }
    impl Out {
        fn flush(&mut self) {
            let line = self.line.split_whitespace().collect::<Vec<_>>().join(" ");
            self.line.clear();
            if line.is_empty() {
                return;
            }
            self.all.push(if self.head {
                Block::Head(line)
            } else if std::mem::take(&mut self.bullet) {
                Block::Bullet(line)
            } else {
                Block::Text(line)
            });
        }
    }
    let mut o = Out {
        all: Vec::new(),
        line: String::new(),
        head: false,
        bullet: false,
    };
    let mut rest = text;
    // Inside a picture or video: nothing of it is shown.
    let mut skip: Option<String> = None;
    while !rest.is_empty() {
        let at = rest.find(['[', '\n', '\\']).unwrap_or(rest.len());
        if skip.is_none() {
            o.line.push_str(&rest[..at]);
        }
        rest = &rest[at..];
        let Some(c) = rest.chars().next() else { break };
        if c == '\n' {
            o.flush();
            rest = &rest[1..];
            continue;
        }
        if c == '\\' {
            // "\[" is a bracket as it is.
            let next = rest[1..].chars().next();
            let (put, len) = match next {
                Some(n @ ('[' | ']' | '\\')) => (n, 2),
                _ => ('\\', 1),
            };
            if skip.is_none() {
                o.line.push(put);
            }
            rest = &rest[len..];
            continue;
        }
        let tag = rest.find(']').map(|end| {
            let inner = &rest[1..end];
            let (close, inner) = match inner.strip_prefix('/') {
                Some(i) => (true, i),
                None => (false, inner),
            };
            let name = inner
                .split([' ', '='])
                .next()
                .unwrap_or_default()
                .to_lowercase();
            (close, name, end + 1)
        });
        let Some((close, name, len)) = tag.filter(|(_, n, _)| TAGS.contains(&n.as_str())) else {
            if skip.is_none() {
                o.line.push('[');
            }
            rest = &rest[1..];
            continue;
        };
        rest = &rest[len..];
        if let Some(s) = &skip {
            if close && *s == name {
                skip = None;
            }
            continue;
        }
        match name.as_str() {
            "img" | "previewyoutube" | "video" | "carousel" if !close => skip = Some(name),
            "h1" | "h2" | "h3" | "h4" | "h5" => {
                o.flush();
                o.head = !close;
            }
            "*" if !close => {
                o.flush();
                o.bullet = true;
            }
            "p" | "list" | "olist" | "table" | "tr" | "quote" | "hr" => o.flush(),
            "td" | "th" if close => o.line.push_str("  "),
            _ => {}
        }
    }
    o.flush();
    o.all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbcode_as_blocks() {
        let b = blocks(
            "[p]Hey [b]folks[/b], see [url=https://x]here[/url].[/p][p][/p]\
             [img src=\"{STEAM_CLAN_IMAGE}/1/a.png\"][/img][img]b.png[/img]\
             [h2][b]FIXES[/b][/h2][list][*][p]One.[/p][/*][*]Two \\[x\\] [1][/*][/list]",
        );
        assert_eq!(
            b,
            [
                Block::Text("Hey folks, see here.".into()),
                Block::Head("FIXES".into()),
                Block::Bullet("One.".into()),
                Block::Bullet("Two [x] [1]".into()),
            ]
        );
    }

    #[test]
    fn events_list() {
        let j = br#"{"success":1,"events":[
            {"gid":"7","event_type":12,"announcement_body":{"headline":"Patch","body":"x","posttime":5}},
            {"gid":"8","event_type":28,"hidden":1,"announcement_body":{"headline":"No","posttime":6}},
            {"gid":"9","event_type":28,"announcement_body":{"headline":"News","posttime":4}}]}"#;
        let v = parse(10, j).unwrap();
        assert_eq!(v.len(), 2);
        assert!(v[0].update && !v[1].update);
        assert_eq!(
            v[0].url(),
            "https://store.steampowered.com/news/app/10/view/7"
        );
    }
}
