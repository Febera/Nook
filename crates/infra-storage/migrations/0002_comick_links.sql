-- Vínculo com o comick.dev. url NULL = "procurei e não achei" (evita buscar de novo a cada abertura).
CREATE TABLE comick_links (
    manga_id      INTEGER PRIMARY KEY REFERENCES mangas(id) ON DELETE CASCADE,
    url           TEXT,
    title         TEXT,
    rating        REAL,
    rating_count  INTEGER,
    cover_url     TEXT,
    gallery       TEXT    NOT NULL DEFAULT '[]',
    manual        INTEGER NOT NULL DEFAULT 0,
    fetched_at    TEXT    NOT NULL
);
