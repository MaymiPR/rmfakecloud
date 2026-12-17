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

# glibc, libgcc and CA certificates, nothing else
FROM gcr.io/distroless/cc-debian12
EXPOSE 3000 8883
ENV DATADIR=/data
VOLUME /data
COPY --from=builder /rmfakecloud /rmfakecloud-rs
ENTRYPOINT ["/rmfakecloud-rs"]
