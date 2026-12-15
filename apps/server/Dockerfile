# poe-agent server image. Build from the repo root:
#   docker build -f apps/server/Dockerfile -t poe-agent-server .
FROM rust:1.100-slim-trixie AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p poe-agent-server \
    && cp target/release/poe-agent-server /poe-agent-server

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /poe-agent-server /usr/local/bin/poe-agent-server
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/poe-agent-server", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/poe-agent-server"]
