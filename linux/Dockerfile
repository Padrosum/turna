# Eski glibc (2.35) ile derlenen dosya, yeni dağıtımların hepsinde çalışır.
FROM rust:1-slim-trixie AS rust
FROM ubuntu:22.04
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends gcc g++ pkg-config libfontconfig-dev ca-certificates patchelf libxkbcommon-x11-0 >/dev/null
COPY --from=rust /usr/local/cargo /usr/local/cargo
COPY --from=rust /usr/local/rustup /usr/local/rustup
ENV RUSTUP_HOME=/usr/local/rustup PATH=/usr/local/cargo/bin:/usr/bin:/bin
