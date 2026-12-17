-- Etapa 4: quando o mangá foi aberto no leitor pela última vez (ordem do "Continuar lendo").
ALTER TABLE mangas ADD COLUMN last_opened_at TEXT;
