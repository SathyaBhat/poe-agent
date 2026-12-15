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
# aws-config runs the profile's `credential_process` through `sh -c`, and distroless has no
# shell. Only the static busybox binary comes in, as /bin/sh.
COPY --from=gcr.io/distroless/cc-debian13:debug-nonroot /busybox/busybox /bin/sh
COPY --from=build /poe-agent-server /usr/local/bin/poe-agent-server
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/poe-agent-server", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/poe-agent-server"]
