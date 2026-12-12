# rmfakecloud: the web ui is built with Node, the server with Rust, and the result runs on distroless.
FROM --platform=$BUILDPLATFORM node:26 AS uibuilder
ENV PNPM_HOME="/pnpm"
ENV PATH="$PNPM_HOME:$PATH"
RUN npm install -g corepack@latest && corepack enable pnpm && corepack install -g pnpm@latest-9
WORKDIR /src
COPY ui .
RUN pnpm install --frozen-lockfile && pnpm build

FROM rust:1-bookworm AS builder
WORKDIR /src
# dependencies first, so they are cached between source changes
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release --locked && rm -rf src
COPY build.rs ./
COPY src ./src
COPY tests/fixtures ./tests/fixtures
# the web ui is embedded into the binary at compile time
COPY --from=uibuilder /src/dist ./ui/dist
RUN touch src/main.rs && cargo build --release --locked

# glibc, libgcc and CA certificates, nothing else
FROM gcr.io/distroless/cc-debian12
EXPOSE 3000 8883
ENV DATADIR=/data
VOLUME /data
# same path as in the Go image, so `docker exec … /rmfakecloud-docker setuser` and compose overrides keep working
COPY --from=builder /src/target/release/rmfakecloud /rmfakecloud-docker
ENTRYPOINT ["/rmfakecloud-docker"]
