# One image that builds and runs all three apps.
ARG BASE=rust:1.100.1-bookworm
FROM node:22-bookworm-slim AS node

FROM ${BASE}
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential pkg-config python3 xvfb xauth ca-certificates \
    libwebkit2gtk-4.1-dev libssl-dev librsvg2-dev \
    libnss3 libasound2 libgbm1 libxss1 libxtst6 libatk-bridge2.0-0 libcups2 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -sf ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -sf ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
    && node --version && npm --version
