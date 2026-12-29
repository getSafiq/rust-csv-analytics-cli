# syntax=docker/dockerfile:1
FROM rust:1-slim AS builder
WORKDIR /app
COPY Cargo.toml ./
COPY src ./src
RUN cargo build --release --bin csvx

FROM debian:bookworm-slim
COPY --from=builder /app/target/release/csvx /usr/local/bin/csvx
ENTRYPOINT ["csvx"]
