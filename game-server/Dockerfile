FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
COPY data ./data
COPY seed-files ./seed-files
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd -r -u 10001 app && mkdir -p /data/uploads && chown app /data/uploads
COPY --from=build /app/target/release/cbfesta-game /usr/local/bin/cbfesta-game
USER app
ENV BIND=0.0.0.0:8080 UPLOAD_DIR=/data/uploads
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s CMD ["/usr/local/bin/cbfesta-game", "--healthcheck"]
CMD ["cbfesta-game"]
