# Imagem de produção do ZERIS (ZERIS-INFRASTRUCTURE.md §3).
# Um binário Rust que serve a API e a interface já compilada; nada de Node em produção (ADR 0009).

# ---- interface ----
FROM node:24-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# ---- servidor ----
FROM rust:1.98-bookworm AS servidor
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates ./crates
# Versão mostrada em Configurações → Sistema. Passe no build:
#   --build-arg ZERIS_COMMIT=$(git rev-parse --short HEAD) --build-arg ZERIS_PUBLICADO_EM=$(date -u +%Y-%m-%dT%H:%M:%S.000Z)
ARG ZERIS_COMMIT=dev
ARG ZERIS_PUBLICADO_EM=
ENV ZERIS_COMMIT=$ZERIS_COMMIT ZERIS_PUBLICADO_EM=$ZERIS_PUBLICADO_EM
RUN cargo build --release --locked -p zeris-servidor

# ---- execução ----
FROM debian:bookworm-slim
RUN groupadd --system --gid 10001 zeris \
    && useradd --system --uid 10001 --gid 10001 --no-create-home --shell /usr/sbin/nologin zeris \
    && install -d -o zeris -g zeris /data
COPY --from=servidor /src/target/release/zeris /usr/local/bin/zeris
COPY --from=web /src/web/dist /app/web
ENV ZERIS_DADOS=/data \
    ZERIS_WEB=/app/web \
    ZERIS_ENDERECO=0.0.0.0:8480 \
    ZERIS_LOG_FORMATO=json
USER zeris
VOLUME ["/data"]
EXPOSE 8480
ENTRYPOINT ["zeris"]
CMD ["serve"]
