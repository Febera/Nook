-- Etapa 6: configurações globais (um JSON por chave; hoje só "app").
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
