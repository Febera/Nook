-- Biblioteca: só metadados e progresso. Imagens nunca entram aqui (ficam no cache em disco).

CREATE TABLE mangas (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    source        TEXT    NOT NULL,                 -- demonic_scans | webtoons | vortex_scans
    url           TEXT    NOT NULL UNIQUE,          -- página da obra na fonte
    title         TEXT    NOT NULL,
    alt_titles    TEXT    NOT NULL DEFAULT '[]',    -- JSON: ["...", "..."]
    cover_url     TEXT,
    status        TEXT,                             -- ongoing | completed | hiatus | dropped
    kind          TEXT,                             -- "Manhwa", "Action"... (rótulo da fonte)
    list          TEXT    NOT NULL DEFAULT 'plan_to_read',
    last_read     REAL,                             -- último capítulo lido até o fim
    added_at      TEXT    NOT NULL,                 -- RFC 3339 (UTC)
    updated_at    TEXT    NOT NULL,
    checked_at    TEXT                              -- última busca da lista de capítulos
);

CREATE INDEX idx_mangas_list ON mangas(list);

CREATE TABLE chapters (
    manga_id      INTEGER NOT NULL REFERENCES mangas(id) ON DELETE CASCADE,
    number        REAL    NOT NULL,
    title         TEXT,
    url           TEXT    NOT NULL,
    released      TEXT,                             -- data (YYYY-MM-DD)
    released_approx INTEGER NOT NULL DEFAULT 0,     -- 1 = calculada de "10 days"
    locked        INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (manga_id, number)
);
