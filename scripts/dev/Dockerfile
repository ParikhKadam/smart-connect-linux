# Build and test image for the daemon's fast dev loop (scripts/dev.sh). Ubuntu 24.04 matches the
# host's glibc, so a debug smartconnectd built here runs on the host.
FROM ubuntu:24.04

RUN apt-get update \
	&& apt-get install -y --no-install-recommends \
		curl build-essential pkg-config libdbus-1-dev ca-certificates git \
	&& rm -rf /var/lib/apt/lists/*

# The toolchain lives in /opt (read-only for the host uid the script runs the container as).
# Registry and build output go to the volume mounted at /cache (see scripts/dev.sh).
ENV RUSTUP_HOME=/opt/rustup \
	CARGO_HOME=/opt/cargo \
	PATH=/opt/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable --no-modify-path \
	&& rm -rf /opt/rustup/tmp /opt/rustup/downloads \
	&& mkdir -p /cache \
	&& chmod 1777 /cache

WORKDIR /src
