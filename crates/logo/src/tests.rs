use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
};

use super::*;

const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 24"><path fill="#2563eb" d="M0 0h48v24H0z"/></svg>"##;

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_fn(width, height, |x, _| {
        // Half of it is red, the other half white that cannot be seen.
        image::Rgba(match x < width / 2 {
            true => [255, 0, 0, 255],
            false => [255, 255, 255, 0],
        })
    });
    let mut file = std::io::Cursor::new(Vec::new());
    image.write_to(&mut file, image::ImageFormat::Png).unwrap();
    file.into_inner()
}

/// Answers with what `pages` has for a path. Gives its address and what was
/// asked.
fn site(
    pages: impl Fn(&str) -> Option<(String, Vec<u8>)> + Send + 'static,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = asked.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            let mut some = [0; 1024];
            while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                match stream.read(&mut some).unwrap() {
                    0 => break,
                    read => request.extend(&some[..read]),
                }
            }
            let request = String::from_utf8(request).unwrap();
            let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
            heard.lock().unwrap().push(request);
            let (head, body) = pages(&path).unwrap_or(("404 Not Found".into(), Vec::new()));
            let head = format!(
                "HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        }
    });
    (address, asked)
}

fn ok(body: impl Into<Vec<u8>>) -> Option<(String, Vec<u8>)> {
    Some(("200 OK".into(), body.into()))
}

fn size(png: &[u8]) -> (u32, u32) {
    let pixels = pixels(png).unwrap();
    (pixels.width, pixels.height)
}

#[test]
fn pictures_get_small() {
    assert_eq!(size(&shrink(&png(512, 256)).unwrap()), (128, 64));
    assert_eq!(size(&shrink(&png(32, 32)).unwrap()), (32, 32));
    assert_eq!(size(&shrink(DRAWING.as_bytes()).unwrap()), (128, 64));
    // The white that cannot be seen does not get into the red edge.
    let small = pixels(&shrink(&png(512, 512)).unwrap()).unwrap();
    for pixel in small.rgba.chunks(4).filter(|pixel| pixel[3] > 40) {
        assert!(
            pixel[0] > 240 && pixel[1] < 16 && pixel[2] < 16,
            "{pixel:?}"
        );
    }
    assert_eq!(shrink(b"hello"), None);
    assert_eq!(shrink(&png(1, 1)), None);
    assert_eq!(
        shrink(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"/>"#),
        None
    );
    assert!(pixels(&png(512, 512)).is_none());
}

#[test]
fn drawings_cannot_harm() {
    let svg = |inside: &str| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 9 9">{inside}</svg>"#
        )
    };
    let deep = "<g>".repeat(60_000) + &"</g>".repeat(60_000);
    assert_eq!(shrink(svg(&deep).as_bytes()), None);
    let mut many = String::from(r#"<rect id="a0" width="9" height="9"/>"#);
    for at in 1..40 {
        let one = format!(r##"<use xlink:href="#a{}"/>"##, at - 1);
        many += &format!(r#"<g id="a{at}">{one}{one}</g>"#);
    }
    assert_eq!(shrink(svg(&many).as_bytes()), None);
    // A file of this computer.
    let folder = std::env::temp_dir().join(format!("logo-{}.png", std::process::id()));
    std::fs::write(&folder, png(64, 64)).unwrap();
    let image = format!(
        r#"<image width="9" height="9" xlink:href="{}"/>"#,
        folder.display()
    );
    assert_eq!(shrink(svg(&image).as_bytes()), None);
    std::fs::remove_file(folder).unwrap();
}

#[test]
fn a_page_names_its_logo() {
    let at = Url::parse("https://example.com/deep/page").unwrap();
    let html = r#"<!DOCTYPE html><html><head><title><link rel=icon href=/no.svg></title>
        <!-- <link rel="icon" href="/old.svg"> -->
        <script>var a = "<link rel='icon' href='/no.svg'>";</script>
        <link rel="stylesheet" href="/a.css"><link rel="mask-icon" href="/mask.svg">
        <link rel="shortcut icon" href=small.ico>
        <LINK REL='icon' sizes="16x16 96x96" HREF='/a.png?v=1&amp;b=2'/>
        <link rel="apple-touch-icon" href="//cdn.example.net/apple.png">
        <link href="/logo.svg#dark" rel="icon" type="image/svg+xml">
        </head><body><link rel="icon" href="/late.svg"></body>"#;
    let found: Vec<String> = icons(html, &at);
    let right = [
        "https://example.com/logo.svg#dark",
        "https://cdn.example.net/apple.png",
        "https://example.com/a.png?v=1&b=2",
        "https://example.com/deep/small.ico",
    ];
    assert_eq!(found, right);
    let based = r#"<base href="https://static.example.com/x/"><link rel=icon href=i.png>"#;
    assert_eq!(icons(based, &at), ["https://static.example.com/x/i.png"]);
    for broken in [
        "<",
        "<link",
        "<link rel",
        "<link rel=",
        "<link rel='icon",
        "<link ===>",
        "<é é=é>",
    ] {
        assert!(icons(broken, &at).is_empty(), "{broken}");
    }
}

fn icons(html: &str, at: &Url) -> Vec<String> {
    let found = page::icons(html, at).into_iter();
    found.map(String::from).collect()
}

#[test]
fn finds_the_logo_of_a_site() {
    let (address, asked) = site(|path| match path {
        "/" => Some(("302 Found\r\nlocation: /home".into(), Vec::new())),
        "/home" => ok(
            r#"<html><link rel=icon type=image/svg+xml href=/gone.svg><link rel=icon href=/right.png>"#,
        ),
        "/right.png" => ok(png(256, 256)),
        _ => None,
    });
    assert_eq!(size(&find(&address).unwrap()), (128, 128));
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 4);
    for request in asked.iter().map(|one| one.to_lowercase()) {
        assert!(!request.contains("cookie") && !request.contains("referer"));
        assert!(!request.contains("vault"));
    }
    // Without a word about it, the old place.
    let (address, _) = site(|path| match path {
        "/" => ok("<html><p>Hello"),
        "/favicon.ico" => ok(png(48, 48)),
        _ => None,
    });
    assert_eq!(size(&find(&address).unwrap()), (48, 48));
    // Inside the page, and a picture at the very address.
    let drawn = data_encoding::BASE64.encode(DRAWING.as_bytes());
    let page = format!(r#"<link rel="icon" href="data:image/svg+xml;base64,{drawn}">"#);
    let (address, _) = site(move |path| match path {
        "/" => ok(page.clone()),
        "/logo" => ok(DRAWING),
        _ => None,
    });
    assert_eq!(size(&find(&address).unwrap()), (128, 64));
    assert_eq!(size(&find(&format!("{address}/logo")).unwrap()), (128, 64));
    assert_eq!(find(&format!("{address}/none")), Err(Error::Nothing));
    assert_eq!(find("file:///etc/passwd"), Err(Error::Address));
    assert_eq!(find("github"), Err(Error::Address));
    assert_eq!(find("http://127.0.0.1:1/"), Err(Error::Unreachable));
}

#[test]
fn the_internet_does_not_lead_home() {
    let (address, asked) = site(|_| ok(DRAWING));
    let inside = Url::parse(&address).unwrap();
    let outside = Url::parse("http://93.184.215.14/").unwrap();
    assert_eq!(Web::to(&outside).get(&inside), Err(Error::Nothing));
    let named = Url::parse(&address.replace("127.0.0.1", "a.localhost")).unwrap();
    assert_eq!(Web::to(&outside).get(&named), Err(Error::Nothing));
    assert!(asked.lock().unwrap().is_empty());
    assert!(Web::to(&inside).get(&inside).is_ok());
    // What began encrypted stays so.
    let encrypted = Url::parse("https://93.184.215.14/").unwrap();
    assert_eq!(Web::to(&encrypted).get(&outside), Err(Error::Nothing));
    for private in [
        "10.0.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.100.1.1",
        "0.0.0.0",
        "::1",
        "fd00::1",
        "fe80::1",
        "::ffff:192.168.1.1",
        "64:ff9b::c0a8:101",
    ] {
        assert!(web::is_private(private.parse().unwrap()), "{private}");
    }
    for public in ["1.1.1.1", "100.10.0.1", "2606:4700::1111", "::ffff:1.1.1.1"] {
        assert!(!web::is_private(public.parse().unwrap()), "{public}");
    }
}

#[test]
fn only_the_front_page_is_asked() {
    let front = |address| front(address).unwrap_or_default();
    assert_eq!(
        front("https://me:pw@example.com:8443/u/me?token=1#x"),
        "https://example.com:8443/"
    );
    assert_eq!(front("http://nas/login"), "http://nas/");
    assert_eq!(front("androidapp://com.example"), "");
    assert_eq!(front("example.com"), "");
}
