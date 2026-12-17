-- Progresso passa a valer pelo maior capítulo: quem já abriu o capítulo N leu os anteriores.
UPDATE mangas
SET last_read = (
    SELECT MAX(c.number) FROM chapters c
    WHERE c.manga_id = mangas.id AND c.locked = 0 AND c.number < mangas.current_chapter
)
WHERE current_chapter IS NOT NULL
  AND (
    SELECT MAX(c.number) FROM chapters c
    WHERE c.manga_id = mangas.id AND c.locked = 0 AND c.number < mangas.current_chapter
  ) > COALESCE(last_read, -1);
