FROM node:26.15.1-bookworm-slim@sha256:91800df00693b328158b9ed5ed77eb28d63afdba500fed37789eed57dc17e214
WORKDIR /app
COPY package.json package-lock.json ./
RUN --mount=type=secret,id=npmrc,target=/root/.npmrc npm ci --ignore-scripts --omit=dev --no-audit --no-fund
COPY checkpoint.mjs supervisor.mjs ./
COPY policy.json /etc/pi/pi.json
COPY models.json /etc/pi/models.json
RUN chmod 0644 /etc/pi/*.json /app/*.mjs /app/package*.json
USER node
EXPOSE 8787
CMD ["node", "supervisor.mjs"]
