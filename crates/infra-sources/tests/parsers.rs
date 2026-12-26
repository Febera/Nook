//! Testes offline dos parsers com HTML real salvo pelo `probe --save` (tests/fixtures/real-*).
//! Se um site mudar o layout, salve o HTML novo por cima do antigo e veja qual teste quebra.

use chrono::{TimeZone, Utc};
use domain::{ReleaseDate, SeriesStatus};
use infra_sources::sources::{demonic, rolia, vortex, webtoons};
use url::Url;

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 11, 12, 0, 0).unwrap()
}

fn url(s: &str) -> Url {
    Url::parse(s).unwrap()
}

// ───────────────────────── demonicscans ─────────────────────────

#[test]
fn demonic_series() {
    let u = url("https://demonicscans.org/manga/The-Greatest-Estate-Developer");
    let info = demonic::parse_series(&fixture("real-demonic-series.html"), &u, now()).unwrap();

    assert_eq!(info.title, "The Greatest Estate Developer");
    assert_eq!(info.status, Some(SeriesStatus::Ongoing));
    assert!(info.alt_titles.iter().any(|t| t == "The World's Best Engineer"));
    assert!(info.cover_url.unwrap().as_str().contains("thumbnails"));
    assert_eq!(info.chapters.len(), 226);
    assert_eq!(info.chapters[0].number.to_string(), "224.1", "mais novo primeiro");
    assert_eq!(info.chapters.last().unwrap().number.to_string(), "1");
    assert!(matches!(info.chapters[1].released, Some(ReleaseDate::Exact(d)) if d.to_string() == "2026-04-01"));
}

#[test]
fn demonic_pages_skip_ad_banner() {
    let ch = url("https://demonicscans.org/chaptered.php?manga=1698&chapter=1");
    let pages = demonic::parse_pages(
        &fixture("real-demonic-chapter.html"),
        &ch,
        &url("https://demonicscans.org/"),
    )
    .unwrap();
    assert_eq!(pages.images.len(), 7, "7 páginas, sem o free_ads.jpg");
    assert!(pages.images.iter().all(|i| i.host_str() == Some("mangareadon.org")));
    assert!(pages.images[0].as_str().ends_with("/1/1.jpg"));
}

#[test]
fn demonic_series_url_from_chapter_page() {
    let ch = url("https://demonicscans.org/chaptered.php?manga=1698&chapter=1");
    let u = demonic::series_url_from_chapter(&fixture("real-demonic-chapter.html"), &ch).unwrap();
    assert_eq!(
        u.as_str(),
        "https://demonicscans.org/manga/The-Greatest-Estate-Developer"
    );
}

#[test]
fn demonic_alternate_host() {
    let u = url("https://cdn2.demoniclibs.com/X/1/1.jpg");
    assert_eq!(
        demonic::alternate_image_url(&u).unwrap().host_str(),
        Some("cdn2.librarydm.com")
    );
    assert!(demonic::alternate_image_url(&url("https://mangareadon.org/X/1.jpg")).is_none());
}

// ───────────────────────── webtoons ─────────────────────────

#[test]
fn webtoons_list_page() {
    let u = url("https://www.webtoons.com/en/action/omniscient-reader/list?title_no=2154&page=1");
    let page = webtoons::parse_list_page(&fixture("real-webtoons-list.html"), &u, now(), true).unwrap();
    let meta = page.meta.unwrap();
    assert_eq!(meta.title, "Omniscient Reader");
    assert_eq!(meta.kind.as_deref(), Some("Action"));
    assert_eq!(meta.status, Some(SeriesStatus::Ongoing));
    assert_eq!(page.episodes.len(), 10);
    assert_eq!(page.episodes[0].number.to_string(), "316");
    let premiere = page.episodes.iter().find(|e| e.number.to_string() == "314").unwrap();
    assert_eq!(
        premiere.title.as_deref(),
        Some("(S2) Ep. 312 - Chapter 51, Colossal Story (1) (Season 2 Premiere)"),
        "sem o selo 'BGM' grudado no título"
    );
    assert!(page.episodes.iter().all(|e| !e.locked));
}

#[test]
fn webtoons_viewer_pages() {
    let ch = url(
        "https://www.webtoons.com/en/action/omniscient-reader/episode-0-prologue/viewer?title_no=2154&episode_no=1",
    );
    let pages = webtoons::parse_pages(
        &fixture("real-webtoons-viewer.html"),
        &ch,
        &url("https://www.webtoons.com/"),
    )
    .unwrap();
    assert_eq!(pages.images.len(), 64);
    assert!(
        pages
            .images
            .iter()
            .all(|i| i.host_str() == Some("webtoon-phinf.pstatic.net"))
    );
}

#[test]
fn webtoons_list_url_from_viewer() {
    let viewer =
        url("https://www.webtoons.com/en/action/omniscient-reader/s2-ep-314/viewer?title_no=2154&episode_no=316");
    assert_eq!(
        webtoons::to_list_url(&viewer).unwrap().as_str(),
        "https://www.webtoons.com/en/action/omniscient-reader/list?title_no=2154"
    );
}

#[test]
fn webtoons_mobile_api_shape() {
    let json: serde_json::Value = serde_json::from_str(
        r#"{"result":{"episodeList":[
            {"episodeNo":2,"episodeTitle":"Ep. 1","viewerLink":"/en/action/x/ep-1/viewer?title_no=1&episode_no=2","exposureDateMillis":1765152000000},
            {"episodeNo":1,"episodeTitle":"Prologue","viewerLink":"https://m.webtoons.com/en/action/x/p/viewer?title_no=1&episode_no=1"}
        ]}}"#,
    )
    .unwrap();
    let eps = webtoons::parse_mobile_api(&json, &url("https://www.webtoons.com/"), now());
    assert_eq!(eps.len(), 2);
    assert_eq!(eps[0].url.host_str(), Some("www.webtoons.com"));
    assert_eq!(
        eps[1].url.host_str(),
        Some("www.webtoons.com"),
        "link do mobile vira desktop"
    );
    assert!(matches!(eps[0].released, Some(ReleaseDate::Exact(_))));
}

// ───────────────────────── vortexscans ─────────────────────────

#[test]
fn vortex_series_reads_all_chapters_from_script() {
    let u = url("https://vortexscans.org/series/omniscient-reader");
    let info = vortex::parse_series(&fixture("real-vortex-series.html"), &u, now()).unwrap();
    assert_eq!(info.title, "Omniscient Reader's Viewpoint");
    assert_eq!(info.kind.as_deref(), Some("Manhwa"));
    assert_eq!(info.status, Some(SeriesStatus::Ongoing));
    assert!(info.alt_titles.iter().any(|t| t == "Omniscient Reader"));
    assert!(info.cover_url.unwrap().as_str().contains("/featured/"));

    assert!(
        info.chapters.len() >= 300,
        "esperava a lista completa, veio {}",
        info.chapters.len()
    );
    assert_eq!(info.chapters[0].number.to_string(), "319");
    assert_eq!(
        info.chapters[0].url.as_str(),
        "https://vortexscans.org/series/omniscient-reader/chapter-319"
    );
    assert!(matches!(info.chapters[0].released, Some(ReleaseDate::Exact(d)) if d.to_string() == "2026-12-08"));
    assert_eq!(info.chapters.last().unwrap().number.to_string(), "0");
    assert!(info.chapters.iter().all(|c| !c.locked));
}

#[test]
fn vortex_pages_from_reader_images() {
    let ch = url("https://vortexscans.org/series/omniscient-reader/chapter-0");
    let pages = vortex::parse_pages(
        &fixture("real-vortex-chapter.html"),
        &ch,
        &url("https://vortexscans.org/"),
    )
    .unwrap();
    assert_eq!(pages.images.len(), 64);
    assert!(pages.images[0].as_str().ends_with("image_001_186ca3a1.webp"));
}

#[test]
fn vortex_series_url_from_chapter() {
    let ch = url("https://vortexscans.org/series/omniscient-reader/chapter-319");
    assert_eq!(
        vortex::to_series_url(&ch).unwrap().as_str(),
        "https://vortexscans.org/series/omniscient-reader"
    );
}

// ───────────────────────── comick.dev ─────────────────────────

#[test]
fn comick_comic_page_uses_main_object_only() {
    use infra_sources::comick;
    let u = url("https://comick.dev/comic/solo-leveling-print-version");
    let meta = comick::parse_comic_page(&fixture("real-comick-comic.html"), &u);
    // A página também traz recomendações e obras relacionadas com nota própria:
    // os valores abaixo têm que ser os da obra da URL.
    assert_eq!(meta.rating, Some(7.11));
    assert_eq!(meta.rating_count, Some(49));
    assert_eq!(meta.gallery.len(), 1, "{:?}", meta.gallery);
    assert_eq!(meta.gallery[0].as_str(), "https://meo.comick.pictures/w7pjLK.jpg");
    assert_eq!(meta.cover_url, meta.gallery.first().cloned());
    assert!(meta.title.is_some());
}

#[test]
fn comick_solo_leveling_page() {
    use infra_sources::comick;
    let u = url("https://comick.dev/comic/00-solo-leveling");
    let html = fixture("real-comick-comic-solo-leveling.html");
    let meta = comick::parse_comic_page(&html, &u);
    assert_eq!(meta.rating, Some(9.19));
    assert_eq!(meta.rating_count, Some(18295));
    assert_eq!(
        meta.cover_url.unwrap().as_str(),
        "https://meo.comick.pictures/0GRgd.jpg"
    );
    assert_eq!(comick::main_comic_hid(&html, &u).as_deref(), Some("71gMd0vF"));
}

#[test]
fn comick_covers_json() {
    use infra_sources::comick;
    let json: serde_json::Value =
        serde_json::from_str(r#"{"md_covers":[{"vol":"1","b2key":"a.jpg"},{"vol":"2","b2key":"b.jpg"}],"lang":"en"}"#)
            .unwrap();
    assert_eq!(comick::parse_covers_json(&json).len(), 2);
}

// ───────────────────────── roliascan ─────────────────────────

#[test]
fn rolia_series_page_and_chapters_api() {
    let u = url("https://roliascan.com/manga/the-boxer/");
    let (info, manga_id) = rolia::parse_series_page(&fixture("real-rolia-series.html"), &u).unwrap();
    assert_eq!(manga_id, "10952");
    assert_eq!(info.title, "The Boxer");
    assert_eq!(info.alt_titles, vec!["더 복서".to_string()]);
    assert_eq!(info.status, Some(SeriesStatus::Completed));
    assert_eq!(info.kind.as_deref(), Some("Manhwa"));
    assert!(
        info.cover_url
            .unwrap()
            .as_str()
            .ends_with("manga-10952-cover-1775133501.webp")
    );

    let json: serde_json::Value = serde_json::from_str(&fixture("real-rolia-chapters.json")).unwrap();
    let (chapters, has_more) = rolia::parse_chapters_json(&json, now()).unwrap();
    assert!(!has_more);
    assert_eq!(chapters.len(), 133);
    assert_eq!(chapters[0].number.to_string(), "133");
    assert_eq!(
        chapters[0].url.as_str(),
        "https://roliascan.com/read/the-boxer/ch133-63264/"
    );
    assert!(chapters.iter().all(|c| !c.locked), "site gratuito");
    // "9 months ago" → data aproximada, ~março de 2026.
    assert!(
        matches!(chapters[0].released, Some(ReleaseDate::Approximate(d)) if d.format("%Y-%m").to_string() == "2026-03")
    );
}

#[test]
fn rolia_chapter_page_and_content_api() {
    let ch = url("https://roliascan.com/read/the-boxer/ch1-63132/");
    assert_eq!(rolia::chapter_id(&ch).as_deref(), Some("63132"));
    let json: serde_json::Value = serde_json::from_str(&fixture("real-rolia-chapter-content.json")).unwrap();
    let pages = rolia::parse_content_json(&json, &ch).unwrap();
    assert_eq!(pages.images.len(), 105);
    assert_eq!(pages.images[0].host_str(), Some("mangataro.yachts"));
    assert!(pages.images[0].path().ends_with("/001.webp"));
    assert_eq!(pages.referer.as_str(), "https://roliascan.com/");
    // A página do capítulo (HTML) também traz o id; usado para validar o formato do link.
    assert!(fixture("real-rolia-chapter.html").contains(r#"data-chapter-id="63133""#));
}

#[test]
fn webtoons_title_with_coin_inside_is_not_locked() {
    let u = url("https://www.webtoons.com/en/fantasy/x/list?title_no=1&page=1");
    let html = r#"<ul id="_listUl">
      <li class="_episodeItem" data-episode-no="7"><a href="/en/fantasy/x/ep-7/viewer?title_no=1&episode_no=7">
        <span class="subj"><span>[7] Coincidence</span></span><span class="date">Jan 1, 2026</span></a></li>
      <li class="_episodeItem" data-episode-no="8"><a href="/en/fantasy/x/ep-8/viewer?title_no=1&episode_no=8">
        <span class="subj"><span>[8] Paid</span></span><span class="ico_fp">FP</span><span class="date">Jan 2, 2026</span></a></li>
    </ul>"#;
    let page = webtoons::parse_list_page(html, &u, now(), false).unwrap();
    let locked: Vec<bool> = page.episodes.iter().map(|e| e.locked).collect();
    assert_eq!(locked, vec![false, true], "só o ícone de Fast Pass conta, não o texto do título");
}

#[test]
fn webtoons_canvas_starts_at_one_and_is_never_locked() {
    assert!(webtoons::is_canvas(&url("https://www.webtoons.com/en/canvas/the-raven-king/list?title_no=722886")));
    assert!(!webtoons::is_canvas(&url("https://www.webtoons.com/en/action/omniscient-reader/list?title_no=2154")));

    let ep = |n: f64, locked: bool| domain::ChapterInfo {
        number: domain::ChapterNumber::new(n).unwrap(),
        title: None,
        url: url(&format!("https://www.webtoons.com/en/canvas/x/ep/viewer?title_no=1&episode_no={n}")),
        released: None,
        locked,
    };
    let mut chapters = vec![ep(70.0, true), ep(4.0, false), ep(5.0, true), ep(61.0, false)];
    webtoons::renumber_canvas(&mut chapters);
    let numbers: Vec<f64> = chapters.iter().map(|c| c.number.value()).collect();
    assert_eq!(numbers, vec![67.0, 1.0, 2.0, 58.0], "o 4 vira 1; a distância entre os demais é mantida");
    assert!(chapters.iter().all(|c| !c.locked));
    assert!(chapters[1].url.as_str().ends_with("episode_no=4"), "a URL não muda");
}
