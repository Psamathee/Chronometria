FROM rust:1-alpine AS builder
RUN apk add --no-cache build-base
WORKDIR /src
COPY Server/Cargo.* ./
COPY Server/src ./src
RUN RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked && \
    ! readelf -l target/release/chronometria | grep -q 'Requesting program interpreter'

FROM scratch
COPY --from=builder /src/target/release/chronometria /chronometria
USER 1000:10
ENV CHRONO_LISTEN=0.0.0.0:18767
EXPOSE 18767
ENTRYPOINT ["/chronometria"]
