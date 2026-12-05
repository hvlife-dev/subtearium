FROM rustlang/rust:nightly-alpine AS builder

RUN apk update && \
    apk add --no-cache bash curl npm libc-dev binaryen

RUN npm install -g sass

RUN curl --proto '=https' --tlsv1.3 -LsSf https://github.com/leptos-rs/cargo-leptos/releases/latest/download/cargo-leptos-installer.sh | sh

WORKDIR /work
COPY rust-toolchain.toml .

# Add the WASM target for the configured toolchain
RUN rustup target add wasm32-unknown-unknown

COPY . .

RUN cargo leptos build --release -vv

# FROM rustlang/rust:nightly-alpine as runner
FROM alpine:latest AS runner

WORKDIR /app

COPY --from=builder /work/target/release/subtearium /app/
COPY --from=builder /work/target/site /app/site
COPY --from=builder /work/Cargo.toml /app/

ENV RUST_LOG="info"
ENV LEPTOS_SITE_ADDR="0.0.0.0:2137"
ENV LEPTOS_SITE_ROOT=./site
EXPOSE 2137

RUN apk add --no-cache tzdata libgcc
CMD ["/app/subtearium"]
