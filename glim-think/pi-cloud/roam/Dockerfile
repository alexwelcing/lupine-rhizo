FROM node:26.15.1-bookworm-slim@sha256:91800df00693b328158b9ed5ed77eb28d63afdba500fed37789eed57dc17e214
WORKDIR /app
COPY package.json package-lock.json ./
RUN --mount=type=secret,id=npmrc,target=/root/.npmrc npm ci --ignore-scripts --omit=dev --no-audit --no-fund
COPY checkpoint.mjs supervisor.mjs ./
COPY policy.json /etc/pi/pi.json
COPY models.json /etc/pi/models.json
# Pi's listed-only policy accepts model declarations at the device layer.
# The default image has no Google provider. Neither image contains credentials.
ARG PI_GOOGLE_PROFILE=off
RUN --mount=type=bind,source=google.json,target=/tmp/google.json case "$PI_GOOGLE_PROFILE" in \
    enabled) install -D -m 0644 /tmp/google.json /etc/pi/models.d/google.json ;; \
    off) true ;; \
    *) exit 1 ;; esac
RUN chmod 0644 /etc/pi/*.json /app/*.mjs /app/package*.json
USER node
EXPOSE 8787
CMD ["node", "supervisor.mjs"]
