# ATLANTICA

Servidor de fotos (Linux + Topcoat + PostgreSQL)
FREE TO USE (open source, MIT Licence)
<img width="568" height="845" alt="image" src="https://github.com/user-attachments/assets/1a9da96f-02b7-4bb8-9a37-ee7fd428404b" />


Fotos guardadas em `BYTEA` no Postgres, servidas por rotas `/res/{entidade}/{identificador}/{recurso}[/{tamanho}]`.
<img width="693" height="943" alt="image" src="https://github.com/user-attachments/assets/9f8583ce-4aa3-4787-bcfb-b942d3037c7d" />

## Requisitos
- Rust **1.99+** (exigência do `topcoat 0.12.1`; use `rustup update`)
- PostgreSQL (a tabela `fotos` é criada sozinha na primeira execução)

## Rodar
```bash
export DATABASE_URL=postgres://postgres:postgres@localhost:5432/fotos
export HOST=127.0.0.1 PORT=3077     # opcionais
cargo run --release
```
Abra http://127.0.0.1:3077/ para a página de upload (arrastar e soltar).

## Rotas
| Método | Rota | O que faz |
|---|---|---|
| GET | `/res/produto/ff89181/cover` | tamanho **padrão** |
| GET | `/res/produto/ff89181/cover/miniatura` | **miniatura** (JPEG ≤ 120 KB) |
| POST | `/res/produto/ff89181/cover` | insere ou sobrescreve (multipart, campo `file`) |
| POST | `/res/produto/ff89181/cover/1920` | idem, salvando o padrão com 1920 px de largura |

```bash
curl -F file=@foto.jpg http://127.0.0.1:3000/res/produto/ff89181/cover
curl -F file=@foto.jpg http://127.0.0.1:3000/res/produto/ff89181/cover/1920
```

## Regras
- Imagem armazenada (padrão) nunca passa de **2 MB**. Se o arquivo enviado passar, a API recomprime em JPEG
  (baixa a qualidade e, se preciso, as dimensões) até caber. O upload aceita até 25 MB; acima disso, 413.
  Se nem reduzindo couber, 413.
- Até 2 MB e sem largura pedida: o arquivo original é guardado como veio (JPEG/PNG/GIF/WebP).
- Miniatura: sempre JPEG, lado maior de até 640 px, recomprimida até ≤ 120 KB.
- `/{tamanho}` no POST é a largura em px (16 a 8192). Imagens menores que isso não são ampliadas.
- Transparência (PNG/WebP) vira fundo branco quando a imagem é convertida para JPEG.
- GET responde com `ETag` e aceita `If-None-Match` (304 sem ler o BYTEA).
- `entidade`, `identificador` e `recurso`: letras, números, `-`, `_` e `.` (até 128).
