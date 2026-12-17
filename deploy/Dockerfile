FROM rust:1.100-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY vendor vendor
COPY apps/kladde/src-tauri apps/kladde/src-tauri
COPY server server
RUN cargo build --release --locked -p kladde-server
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --uid 10001 --no-create-home --shell /usr/sbin/nologin kladde && install -d -o kladde -g kladde -m 0700 /data
COPY --from=build /src/target/release/kladde-server /usr/local/bin/kladde-server
USER 10001:10001
ENV LISTEN_ADDR=0.0.0.0:7341 BLOB_DIR=/data/blobs OPAQUE_SETUP_FILE=/data/opaque.setup
ENTRYPOINT ["/usr/local/bin/kladde-server"]
