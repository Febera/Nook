-- Etapa 3: capítulo aberto por último e ajustes do leitor por mangá (JSON; NULL = padrão global).
ALTER TABLE mangas ADD COLUMN current_chapter REAL;
ALTER TABLE mangas ADD COLUMN reader_prefs TEXT;
