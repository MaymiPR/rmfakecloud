# rmfakecloud: the web ui is built with Node, the server with Rust, and the result runs on distroless.

FROM --platform=$BUILDPLATFORM node:26 AS uibuilder
ENV PNPM_HOME="/pnpm"
ENV PATH="$PNPM_HOME:$PATH"
# Node's own deprecation notices about the package tools' code, not about this project
ENV NODE_OPTIONS="--no-deprecation"
RUN npm install -g corepack@latest && corepack enable pnpm && corepack install -g pnpm@latest-10
WORKDIR /src
COPY ui .
RUN pnpm install --frozen-lockfile && pnpm build

FROM rust:1-bookworm AS builder
# the commit, shown in the web ui next to the version
ARG REVISION=""
# "latest" for an image built from main, empty for a release; and when its commit was made
ARG CHANNEL=""
ARG BUILT=""
ENV RM_REVISION=$REVISION RM_CHANNEL=$CHANNEL RM_BUILT=$BUILT
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
# the convert code the server shares with the tablet's own converter (tablet/convert, a member of the workspace)
COPY crates ./crates
# the reMarkable's setup script and patches, which the server serves (src/tablet.rs takes them in when it compiles)
COPY tablet ./tablet
# the web ui is embedded into the program at compile time
COPY --from=uibuilder /src/dist ./ui/dist
# the crates, the git dependencies (rmapi) and the build folder are kept between builds on the same machine
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked && cp target/release/rmfakecloud /rmfakecloud
# rm-convert, the converter that runs on the tablet itself: built for the tablet's processor as one static file,
# linked by the linker Rust ships, so the image holds what the tablet link installs (docs/usage/convert.md)
RUN rustup target add aarch64-unknown-linux-musl
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld cargo build --release --locked -p rm-convert --target aarch64-unknown-linux-musl \
    && cp target/aarch64-unknown-linux-musl/release/rm-convert /rm-convert

# glibc, libgcc and CA certificates, nothing else
FROM gcr.io/distroless/cc-debian12
EXPOSE 3000 8883
ENV DATADIR=/data
VOLUME /data
COPY --from=builder /rmfakecloud /rmfakecloud-rs
# for the tablet, not run here
COPY --from=builder /rm-convert /tablet/rm-convert
ENTRYPOINT ["/rmfakecloud-rs"]
