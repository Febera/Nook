-- Capítulos lidos um a um: só fica lido o capítulo que o usuário abriu e leu até o fim.
-- O "progresso" (carrossel, continuar) usa o maior número desta tabela.
CREATE TABLE read_chapters (
    manga_id  INTEGER NOT NULL REFERENCES mangas(id) ON DELETE CASCADE,
    number    REAL    NOT NULL,
    read_at   TEXT    NOT NULL,
    PRIMARY KEY (manga_id, number)
);

-- Do histórico antigo só dá para afirmar o maior capítulo lido.
INSERT INTO read_chapters (manga_id, number, read_at)
SELECT id, last_read, strftime('%Y-%m-%dT%H:%M:%SZ', 'now') FROM mangas WHERE last_read IS NOT NULL;

ALTER TABLE mangas DROP COLUMN last_read;
