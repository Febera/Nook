# Fixtures de HTML

Os arquivos `real-*.html` são páginas reais salvas com `cargo run -p probe -- all --save`
(dezembro/2026). Os testes em `tests/parsers.rs` rodam o parse sobre eles, offline.

Quando um site mudar o layout: rode o probe com `--save`, copie o HTML novo por cima
do `real-*` correspondente e rode `cargo test`: o teste que quebrar mostra o ponto exato.
