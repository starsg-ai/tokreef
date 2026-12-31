# Stage 1: Build frontend
FROM node:22-alpine@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400 AS frontend
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund --ignore-scripts
COPY web/ ./
RUN npm run build

# Stage 2: Build backend
FROM rust:1.97-slim-bookworm@sha256:2775a09d208ff0d7c1f50490c45b62db929e87ba1dcbc3f2132ac71a704bcdd3 AS backend
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock LICENSE NOTICE THIRD_PARTY_NOTICES.md TRADEMARKS.md ./
COPY licenses/ licenses/
COPY src/ src/
COPY migrations/ migrations/
COPY --from=frontend /app/web/dist/ web/dist/
RUN cargo build --release --locked

# Stage 3: Runtime
FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=backend /app/target/release/tokreef /app/tokreef
COPY --from=backend /app/migrations/ /app/migrations/
LABEL org.opencontainers.image.title="TokReef" org.opencontainers.image.version="1.0.0" org.opencontainers.image.licenses="Apache-2.0" org.opencontainers.image.vendor="Starsg"
COPY LICENSE NOTICE THIRD_PARTY_NOTICES.md TRADEMARKS.md /usr/share/doc/tokreef/
COPY licenses/ /usr/share/doc/tokreef/licenses/
RUN mkdir -p /data && mkdir -p -m 700 /run/secrets/tokreef
ENV TOKREEF_KEY_DIR=/run/secrets/tokreef

RUN chown 10001:10001 /data /run/secrets/tokreef && chmod 0700 /data
USER 10001:10001
ENV TOKREEF_CONTAINER=1
WORKDIR /data
VOLUME /data
EXPOSE 8080 8081

CMD ["/app/tokreef"]
