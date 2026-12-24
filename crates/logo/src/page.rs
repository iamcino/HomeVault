//! What a page says about its logo.

use data_encoding::BASE64;
use percent_encoding::percent_decode_str;
use url::Url;

/// The pictures that a page names as its logo, the best first.
pub fn icons(html: &str, at: &Url) -> Vec<Url> {
    let mut base = at.clone();
    let mut found = Vec::new();
    for tag in tags(html) {
        let href = tag.get("href");
        match tag.name.as_str() {
            "base" => base = href.and_then(|href| at.join(href).ok()).unwrap_or(base),
            "link" => {
                let Some(worth) = worth(&tag) else { continue };
                let link = href.and_then(|href| base.join(href.trim()).ok());
                found.extend(link.map(|link| (worth, link)));
            }
            // From here on it is only what the page shows.
            "body" => break,
            _ => {}
        }
    }
    found.sort_by_key(|(worth, _)| std::cmp::Reverse(*worth));
    let mut links: Vec<Url> = Vec::new();
    for (_, link) in found {
        if !links.contains(&link) {
            links.push(link);
        }
    }
    links
}

/// The higher the better. None is no logo.
fn worth(tag: &Tag) -> Option<u32> {
    let rel = tag.get("rel")?.to_ascii_lowercase();
    let is = |what: &str| rel.split_whitespace().any(|one| one == what);
    let apple = is("apple-touch-icon") || is("apple-touch-icon-precomposed");
    if !apple && !is("icon") {
        return None;
    }
    let href = tag.get("href")?.to_ascii_lowercase();
    let drawn = tag.get("type").is_some_and(|kind| kind.contains("svg"))
        || href.split(['?', '#']).next()?.ends_with(".svg");
    if drawn {
        return Some(1000);
    }
    let sizes = tag.get("sizes").unwrap_or_default().to_ascii_lowercase();
    let sizes = sizes.split_whitespace();
    let side = sizes.filter_map(|one| one.split('x').next()?.parse::<u32>().ok());
    let side = side.max().unwrap_or(if apple { 180 } else { 32 });
    // Much larger than needed only takes longer.
    Some(if side > 512 { 128 } else { side })
}

/// The file in a `data:` link.
pub fn data(link: &Url) -> Option<Vec<u8>> {
    let (kind, body) = link.path().split_once(',')?;
    let mut bytes: Vec<u8> = percent_decode_str(body).collect();
    if kind.ends_with(";base64") {
        bytes.retain(|byte| !byte.is_ascii_whitespace());
        return BASE64.decode(&bytes).ok();
    }
    Some(bytes)
}

struct Tag {
    name: String,
    values: Vec<(String, String)>,
}

impl Tag {
    fn get(&self, name: &str) -> Option<&str> {
        let mut values = self.values.iter();
        let found = values.find(|(one, _)| one == name)?;
        Some(&found.1)
    }
}

/// The opening tags. Enough of HTML for the head of a page.
fn tags(html: &str) -> impl Iterator<Item = Tag> + '_ {
    let mut rest = html;
    std::iter::from_fn(move || loop {
        rest = &rest[rest.find('<')? + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = &comment[comment.find("-->")? + 3..];
            continue;
        }
        if !rest.starts_with(|first: char| first.is_ascii_alphabetic()) {
            continue;
        }
        let end = rest.find(|one: char| one.is_whitespace() || matches!(one, '>' | '/'))?;
        let name = rest[..end].to_ascii_lowercase();
        rest = &rest[end..];
        let mut values = Vec::new();
        loop {
            rest = rest.trim_start_matches(|one: char| one.is_whitespace() || one == '/');
            if rest.is_empty() {
                return None;
            }
            if let Some(after) = rest.strip_prefix('>') {
                rest = after;
                break;
            }
            values.push(value(&mut rest)?);
        }
        // Its text is no HTML.
        if matches!(name.as_str(), "script" | "style" | "title") {
            let close = format!("</{name}");
            let end = rest.as_bytes().windows(close.len());
            let mut end = end.map(|some| some.eq_ignore_ascii_case(close.as_bytes()));
            rest = &rest[end.position(|is| is)?..];
        }
        return Some(Tag { name, values });
    })
}

/// Takes `name`, `name=value`, `name="value"` or `name='value'`.
fn value(rest: &mut &str) -> Option<(String, String)> {
    let ends = |one: char| one.is_whitespace() || matches!(one, '=' | '>' | '/');
    // Always takes something, also of what is no name.
    let first = rest.chars().next()?.len_utf8();
    let end = rest[first..].find(ends).map_or(rest.len(), |at| at + first);
    let name = rest[..end].to_ascii_lowercase();
    *rest = rest[end..].trim_start();
    let Some(after) = rest.strip_prefix('=') else {
        return Some((name, String::new()));
    };
    let after = after.trim_start();
    let (text, left) = match after.chars().next()? {
        quote @ ('"' | '\'') => after[1..].split_once(quote)?,
        _ => {
            let end = after.find(|one: char| one.is_whitespace() || one == '>')?;
            after.split_at(end)
        }
    };
    *rest = left;
    Some((name, plain(text)))
}

/// Without the signs that HTML writes in another way in an address.
fn plain(text: &str) -> String {
    let text = text.replace("&#x2F;", "/").replace("&#47;", "/");
    let text = text.replace("&quot;", "\"").replace("&#39;", "'");
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}
