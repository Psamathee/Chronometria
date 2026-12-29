FROM rust:1-alpine AS builder
RUN apk add --no-cache build-base binutils
WORKDIR /src
ARG CARGO_BUILD_JOBS
COPY Server/Cargo.toml Server/Cargo.lock ./
COPY Server/src ./src

# Keep static linking flags off host build scripts and procedural macros.
# Buildx runs this stage in the selected platform's Rust image.
RUN set -eu; \
    target="$(rustc -vV | sed -n 's/^host: //p')"; \
    test -n "$target"; \
    RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked --target "$target"; \
    cp "target/$target/release/chronometria" /chronometria; \
    readelf -lW /chronometria > /tmp/program-headers; \
    if grep -q 'INTERP' /tmp/program-headers; then echo 'Expected a static executable' >&2; exit 1; fi

FROM scratch
COPY --from=builder /chronometria /chronometria
USER 1000:10
ENV CHRONO_LISTEN=0.0.0.0:18767
EXPOSE 18767
ENTRYPOINT ["/chronometria"]
