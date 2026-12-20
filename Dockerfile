FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.* build.rs .
COPY migrations migrations
COPY src src
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/app/target cargo build --locked --release && cp target/release/nadjistan /api
FROM debian:bookworm-slim
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build /api /api
COPY migrations /migrations
RUN install -d -o 10001 -g 10001 -m 0700 /photos
USER 10001:10001
ENTRYPOINT ["/api"]
