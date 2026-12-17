# Leitor de Mangás

App desktop (Windows) para acompanhar e ler mangás: Tauri 2 + React no visual,
Rust por baixo (scraping, banco SQLite e cache de imagens).

| Etapa | Conteúdo | Situação |
|---|---|---|
| 0 | Viabilidade do scraping (CLI `probe`) | ✔ concluída |
| 1 | Esqueleto Tauri + SQLite + cache de 100 MB + adicionar por URL | ✔ |
| 2 | Página do mangá completa (fundo do comick, painel lateral, listas) | ✔ |
| 3 | Leitor (capítulo a capítulo e rolagem infinita) | ✔ |
| 4 | Home (carrossel, Continuar lendo) e página de Listas | ✔ |
| 5 | Atualização a cada 30 min, bandeja, notificação, reserva vortex | ✔ |
| 6 | Configurações globais + trocar fonte | ← esta versão |
| 7 | Instalador | |

## Estrutura

```
leitor-mangas/
├── Cargo.toml                 # workspace Rust
├── package.json               # frontend (Vite + React + TS + Tailwind)
├── src/                       # React
│   ├── lib/api.ts             # chamadas ao Rust (invoke) + tipos
│   ├── lib/img.ts             # URL remota -> protocolo mangaimg (cache)
│   ├── components/            # TopBar, CachedImage, Toasts, MangaCard, CacheUsage
│   ├── components/reader/     # ReaderImage, ReaderFab (botão de ajustes)
│   └── pages/                 # HomePage, ListsPage, MangaPage, ReaderPage, SettingsPage
├── src-tauri/                 # app Tauri (raiz de composição)
│   └── src/{lib, state, commands, protocol, updater, tray}.rs
└── crates/
    ├── domain/                # entidades + portas (traits). Sem rede, sem banco.
    ├── application/           # casos de uso (LibraryService)
    ├── infra-sources/         # scraping: demonic, webtoons, vortex, comick + download de imagens
    ├── infra-storage/         # SQLite (sqlx + migrações) e cache de imagens em disco (LRU)
    └── probe/                 # CLI de diagnóstico contra os sites reais
```

Onde ficam os dados no Windows:

- Banco: `%APPDATA%\com.felipe.leitormangas\library.db` (só metadados e progresso)
- Imagens: `%LOCALAPPDATA%\com.felipe.leitormangas\images\` (apagar a pasta é seguro; elas são baixadas de novo)

## Pré-requisitos (Windows)

- Rust stable 1.88+ (toolchain MSVC) via https://rustup.rs
- Visual Studio Build Tools 2022, carga "Desenvolvimento para desktop com C++"
- Node.js 20+ (LTS) — https://nodejs.org
- WebView2: já vem no Windows 10/11 atualizado

## Rodando o app

```powershell
npm install          # só na primeira vez (e quando o package.json mudar)
npm run tauri dev    # abre o app com recarga automática do React
```

A primeira compilação do Tauri leva vários minutos. Mudanças no React aparecem na hora;
mudanças em Rust recompilam e reabrem a janela sozinhas.

Testes e checagens:

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
npm run build        # checa os tipos do TypeScript e gera dist/
```

Logs mais detalhados do backend: `$env:RUST_LOG="debug"; npm run tauri dev`

## Probe (diagnóstico do scraping)

```powershell
cargo run -p probe -- all --save
cargo run -p probe -- series "https://demonicscans.org/manga/The-Greatest-Estate-Developer"
cargo run -p probe -- pages  "https://demonicscans.org/chaptered.php?manga=1698&chapter=223" --download 2
cargo run -p probe -- fallback "Omniscient Reader's Viewpoint"
cargo run -p probe -- comick-search "Solo Leveling" --save
cargo run -p probe -- series "https://roliascan.com/manga/the-boxer/"
cargo run -p probe -- pages  "https://roliascan.com/read/the-boxer/ch2-63133/" --download 2
```

Para gravar o log com acentos corretos:

```powershell
[Console]::OutputEncoding = [Text.Encoding]::UTF8
cargo run -p probe -- all --save | Tee-Object probe-output\log.txt
```

## Estado de cada fonte

| Fonte | Como lê | Validado com HTML real |
|---|---|---|
| demonicscans | lista `a.chplinks`; páginas `img.imgholder[onerror]` (ignora o banner de anúncio) | ✔ obra e capítulo |
| webtoons | 1ª página da lista (metadados) + API mobile com todos os episódios; se a API falhar, páginas em paralelo | ✔ 316 episódios em ~2,5 s |
| vortexscans | dados embutidos no `<script>` (`initialChapters`, todos os capítulos, datas exatas); páginas `img[data-reader-page-image]`; reserva por `api.vortexscans.org/api/query` | ✔ obra, capítulo e busca por título (ignora versões novel) |
| roliascan | obra: HTML (`data-manga-id`, título, alternativo, capa, JSON-LD com tipo/status); capítulos: `/auth/manga-chapters` (JSON, datas relativas); páginas: `/auth/chapter-content` (imagens em `mangataro.yachts`) | ✔ The Boxer: 133 capítulos, 105 páginas no cap. 1 (respostas reais gravadas) |
| comick.dev | busca: `api.comick.dev/v1.0/search/`; obra: dados embutidos na página (stream RSC); capas: `api.comick.dev/comic/{slug}/covers` | ✔ busca, nota, votos e 41 capas (Solo Leveling) |

## Atualizando por patch

A partir da v3, cada versão chega como um arquivo `.patch` (formato `git format-patch`).
Na primeira vez, transforme a pasta em repositório com o estado atual:

```powershell
git init
git add -A
git commit -m "Etapa 0 v2 (base)"
```

Depois, para cada patch recebido:

```powershell
git am caminho\para\0001-....patch
```

Se o `git am` reclamar, use `git apply --3way caminho\para\arquivo.patch` e me avise.
