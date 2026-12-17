-- Quando o usuário clicou no mangá por último (abriu a página da obra ou um capítulo).
ALTER TABLE mangas ADD COLUMN last_viewed_at TEXT;
UPDATE mangas SET last_viewed_at = last_opened_at WHERE last_opened_at IS NOT NULL;
