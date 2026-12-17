//! `probe`: testa os scrapers contra os sites de verdade.
//!
//! Exemplos (rode na raiz do projeto):
//! ```text
//! cargo run -p probe -- series https://demonicscans.org/manga/The-Greatest-Estate-Developer --save
//! cargo run -p probe -- pages  "https://demonicscans.org/chaptered.php?manga=1698&chapter=223" --download 2
//! cargo run -p probe -- pages  "https://roliascan.com/read/the-boxer/ch2-63133/" --download 2
//! cargo run -p probe -- comick-search "Solo Leveling" --save
//! cargo run -p probe -- fallback "Omniscient Reader's Viewpoint"
//! cargo run -p probe -- inspect https://comick.dev/search?q=solo --save
//! cargo run -p probe -- all --save
//! ```

use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use domain::{ChapterSource, MetadataProvider, SeriesInfo};
use infra_sources::comick::{self, Comick};
use infra_sources::http::detect_block;
use infra_sources::{HttpClient, Sources, VortexScans};
use regex::Regex;
use url::Url;

#[derive(Parser)]
#[command(
    name = "probe",
    about = "Valida os scrapers do leitor de mangás contra os sites reais"
)]
struct Cli {
    /// Grava o HTML bruto em `probe-output/` (mande essa pasta se algo falhar).
    #[arg(long, global = true)]
    save: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Página da obra: título, capa, status e capítulos.
    Series { url: Url },
    /// Imagens de um capítulo.
    Pages {
        url: Url,
        /// Baixa as N primeiras imagens (com Referer) para conferir se não há bloqueio.
        #[arg(long, default_value_t = 0)]
        download: usize,
    },
    /// Metadados de uma obra no comick.dev (nota, votos, imagens).
    Comick { url: Url },
    /// Casamento automático por título no comick.dev.
    ComickSearch { title: String },
    /// Reserva: procura a obra no vortexscans pelo título.
    Fallback { title: String },
    /// Diagnóstico bruto de qualquer URL (status, bloqueio, JSON embutido, APIs citadas).
    Inspect { url: Url },
    /// Roda uma bateria de testes em todos os sites com URLs de exemplo.
    All,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let cli = Cli::parse();
    let http = HttpClient::new()?;
    let out_dir = cli.save.then(|| PathBuf::from("probe-output"));
    if let Some(d) = &out_dir {
        std::fs::create_dir_all(d)?;
    }
    let ctx = Ctx {
        http: http.clone(),
        sources: Sources::new(&http),
        out_dir,
    };

    match cli.cmd {
        Cmd::Series { url } => ctx.series(&url).await.map(|_| ()),
        Cmd::Pages { url, download } => ctx.pages(&url, download).await,
        Cmd::Comick { url } => ctx.comick(&url).await,
        Cmd::ComickSearch { title } => ctx.comick_search(&title).await,
        Cmd::Fallback { title } => ctx.fallback(&title).await,
        Cmd::Inspect { url } => ctx.inspect(&url).await,
        Cmd::All => ctx.all().await,
    }
}

struct Ctx {
    http: HttpClient,
    sources: Sources,
    out_dir: Option<PathBuf>,
}

impl Ctx {
    async fn save(&self, label: &str, url: &Url) {
        let Some(dir) = &self.out_dir else { return };
        match self.http.fetch_raw(url, None).await {
            Ok(f) => {
                let path = dir.join(format!("{}.html", safe_name(label)));
                match std::fs::write(&path, &f.body) {
                    Ok(()) => println!("  💾 HTML salvo em {} (HTTP {})", path.display(), f.status),
                    Err(e) => println!("  ⚠ não consegui salvar {}: {e}", path.display()),
                }
            }
            Err(e) => println!("  ⚠ não consegui baixar para salvar: {e}"),
        }
    }

    async fn series(&self, url: &Url) -> Result<SeriesInfo> {
        header(&format!("Obra: {url}"));
        self.save(&format!("series-{}", host_and_path(url)), url).await;
        let source = self.sources.for_url(url)?;
        let t = Instant::now();
        let info = source
            .series(url)
            .await
            .with_context(|| format!("falha em {}", source.id()))?;
        print_series(&info, t.elapsed().as_millis());
        Ok(info)
    }

    async fn pages(&self, url: &Url, download: usize) -> Result<()> {
        header(&format!("Capítulo: {url}"));
        self.save(&format!("chapter-{}", host_and_path(url)), url).await;
        let source = self.sources.for_url(url)?;
        let pages = source
            .pages(url)
            .await
            .with_context(|| format!("falha em {}", source.id()))?;
        println!("  ✔ {} imagens (Referer: {})", pages.images.len(), pages.referer);
        for (i, img) in pages.images.iter().take(5).enumerate() {
            println!("    {:>3}. {img}", i + 1);
        }
        if pages.images.len() > 5 {
            println!("    ... e mais {}", pages.images.len() - 5);
        }
        for img in pages.images.iter().take(download) {
            let with = self.http.fetch_bytes(img, Some(&pages.referer)).await;
            let without = self.http.fetch_bytes(img, None).await;
            println!(
                "  ⬇ {}\n      com Referer: {}\n      sem Referer: {}",
                img,
                describe_download(&with),
                describe_download(&without)
            );
        }
        Ok(())
    }

    async fn comick(&self, url: &Url) -> Result<()> {
        header(&format!("comick: {url}"));
        self.save(&format!("comick-{}", host_and_path(url)), url).await;
        let meta = Comick::new(self.http.clone()).metadata(url).await?;
        println!("  título:   {}", meta.title.as_deref().unwrap_or("—"));
        println!("  nota:     {}", meta.rating.map_or("—".into(), |r| r.to_string()));
        println!(
            "  votos:    {}",
            meta.rating_count.map_or("—".into(), |r| r.to_string())
        );
        println!("  capa:     {}", meta.cover_url.as_ref().map_or("—", Url::as_str));
        println!("  galeria:  {} imagens", meta.gallery.len());
        for g in meta.gallery.iter().take(5) {
            println!("            {g}");
        }
        if meta.rating.is_none() && meta.gallery.is_empty() {
            println!("  ⚠ nada extraído: a página provavelmente é montada por JavaScript. Rode `inspect` nela.");
        }
        Ok(())
    }

    /// Mostra status e o começo da resposta de uma URL (diagnóstico de APIs).
    async fn peek(&self, url: &Url, referer: &Url) {
        match self.http.fetch_raw(url, Some(referer)).await {
            Ok(f) => {
                let preview: String = f.body.chars().filter(|c| !c.is_control()).take(220).collect();
                println!(
                    "    HTTP {} [{}] {url}\n      {preview}",
                    f.status,
                    f.content_type.as_deref().unwrap_or("?")
                );
            }
            Err(e) => println!("    erro {url}: {e}"),
        }
    }

    async fn comick_search(&self, title: &str) -> Result<()> {
        let c = Comick::new(self.http.clone());
        let referer = Url::parse("https://comick.dev/")?;
        header(&format!("comick busca: \"{title}\""));
        println!("  Endpoints de API testados:");
        for api in c.search_api_urls(title) {
            self.peek(&api, &referer).await;
        }
        let url = c.search_url(title);
        self.save(&format!("comick-search-{title}"), &url).await;
        let html = self.http.fetch_html(&url, None).await?;
        println!(
            "  {} candidatos no HTML da busca",
            comick::parse_search(&html, &url).len()
        );

        match c.find_by_title(&[title.to_owned()]).await? {
            Some(u) => {
                println!("  ✔ melhor correspondência: {u}");
                if let Some(slug) = u.path_segments().and_then(|mut s| s.nth(1)).map(str::to_owned) {
                    println!("  Endpoints da obra:");
                    for api in c.comic_api_urls(&slug) {
                        self.peek(&api, &referer).await;
                    }
                    println!("  Endpoint de capas:");
                    for api in c.covers_api_urls(&slug) {
                        self.peek(&api, &referer).await;
                    }
                }
                self.comick(&u).await
            }
            None => bail!("nenhuma correspondência no comick (veja os endpoints acima)"),
        }
    }

    async fn fallback(&self, title: &str) -> Result<()> {
        header(&format!("Reserva vortexscans: \"{title}\""));
        let api = VortexScans::search_api_url(title);
        println!("  API de busca:");
        self.peek(&api, &Url::parse("https://vortexscans.org/")?).await;
        let vortex = VortexScans::new(self.http.clone());
        match vortex.find_by_title(&[title.to_owned()]).await? {
            Some(info) => {
                print_series(&info, 0);
                Ok(())
            }
            None => bail!("não encontrado nem pela API nem pelo slug derivado do título"),
        }
    }

    async fn inspect(&self, url: &Url) -> Result<()> {
        header(&format!("Inspeção: {url}"));
        let t = Instant::now();
        let f = self.http.fetch_raw(url, None).await?;
        println!(
            "  HTTP {} em {} ms → {}",
            f.status,
            t.elapsed().as_millis(),
            f.final_url
        );
        println!("  Content-Type: {}", f.content_type.as_deref().unwrap_or("—"));
        println!("  tamanho: {} KB", f.body.len() / 1024);
        println!(
            "  bloqueio anti-bot: {}",
            detect_block(f.status, &f.body).unwrap_or_else(|| "não detectado".into())
        );
        let lower = f.body.to_lowercase();
        for (label, needle) in [
            ("__NEXT_DATA__", "__next_data__"),
            ("self.__next_f (Next.js App Router)", "self.__next_f"),
            ("texto \"Loading\"", "loading"),
        ] {
            println!("  {label}: {}", if lower.contains(needle) { "sim" } else { "não" });
        }
        println!("  <img>: {}", lower.matches("<img").count());
        println!("  blocos JSON aproveitáveis: {}", comick::embedded_json(&f.body).len());

        static API: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"https?://[a-z0-9.-]*(?:api)[a-z0-9.-]*\.[a-z]{2,}[^"'\s<>\\]*"#).unwrap());
        let mut apis: Vec<&str> = API.find_iter(&f.body).map(|m| m.as_str()).collect();
        apis.sort_unstable();
        apis.dedup();
        println!(
            "  URLs de API citadas no HTML: {}",
            if apis.is_empty() {
                "nenhuma".into()
            } else {
                apis.len().to_string()
            }
        );
        for a in apis.iter().take(15) {
            println!("    {a}");
        }
        if let Some(dir) = &self.out_dir {
            let path = dir.join(format!("inspect-{}.html", safe_name(&host_and_path(url))));
            std::fs::write(&path, &f.body)?;
            println!("  💾 HTML salvo em {}", path.display());
        }
        Ok(())
    }

    async fn all(&self) -> Result<()> {
        let mut report: Vec<(String, Result<(), String>)> = Vec::new();
        let mut push = |name: &str, r: Result<()>| report.push((name.to_owned(), r.map_err(|e| format!("{e:#}"))));

        let samples = [
            "https://demonicscans.org/manga/The-Greatest-Estate-Developer",
            "https://www.webtoons.com/en/action/omniscient-reader/list?title_no=2154",
            "https://vortexscans.org/series/omniscient-reader",
            "https://roliascan.com/manga/the-boxer/",
        ];
        for s in samples {
            let url = Url::parse(s)?;
            match self.series(&url).await {
                Ok(info) => {
                    push(&format!("obra {}", info.source), Ok(()));
                    if let Some(ch) = info.chapters.iter().rev().find(|c| !c.locked) {
                        let r = self.pages(&ch.url, 1).await;
                        push(&format!("capítulo {}", info.source), r);
                    }
                }
                Err(e) => push(&format!("obra {}", url.host_str().unwrap_or("?")), Err(e)),
            }
        }
        push("reserva vortex", self.fallback("Omniscient Reader's Viewpoint").await);
        push("comick busca", self.comick_search("Solo Leveling").await);
        push(
            "comick inspect",
            self.inspect(&Url::parse("https://comick.dev/search?q=solo%20leveling")?)
                .await,
        );

        header("Resumo");
        for (name, r) in &report {
            match r {
                Ok(()) => println!("  ✔ {name}"),
                Err(e) => println!("  ✘ {name}: {e}"),
            }
        }
        if report.iter().any(|(_, r)| r.is_err()) {
            bail!("algumas verificações falharam (veja acima)");
        }
        Ok(())
    }
}

fn print_series(info: &SeriesInfo, ms: u128) {
    println!(
        "  ✔ {} ({}){}",
        info.title,
        info.source,
        if ms > 0 { format!(" em {ms} ms") } else { String::new() }
    );
    if !info.alt_titles.is_empty() {
        println!("    alternativos: {}", info.alt_titles.join(" | "));
    }
    println!("    capa:     {}", info.cover_url.as_ref().map_or("—", Url::as_str));
    println!("    status:   {:?}", info.status);
    println!("    tipo:     {}", info.kind.as_deref().unwrap_or("—"));
    let locked = info.chapters.iter().filter(|c| c.locked).count();
    println!("    capítulos: {} ({} bloqueados)", info.chapters.len(), locked);
    for c in info.chapters.iter().take(5) {
        let date = c.released.map_or("sem data".into(), |d| match d {
            domain::ReleaseDate::Exact(x) => x.to_string(),
            domain::ReleaseDate::Approximate(x) => format!("~{}", x.date_naive()),
        });
        println!(
            "      #{:<7} {:<12} {}{}",
            c.number.to_string(),
            date,
            c.title.as_deref().unwrap_or(""),
            if c.locked { "  🔒" } else { "" }
        );
    }
    if let Some(last) = info.chapters.last() {
        println!("      ... primeiro: #{} {}", last.number, last.url);
    }
}

fn describe_download(r: &Result<(u16, Option<String>, Vec<u8>), domain::SourceError>) -> String {
    match r {
        Ok((status, ct, bytes)) => format!(
            "HTTP {status}, {}, {} KB",
            ct.as_deref().unwrap_or("?"),
            bytes.len() / 1024
        ),
        Err(e) => format!("erro: {e}"),
    }
}

fn header(s: &str) {
    println!("\n━━ {s}");
}

fn host_and_path(url: &Url) -> String {
    format!("{}{}", url.host_str().unwrap_or(""), url.path())
}

fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    cleaned.chars().take(100).collect()
}
