/**
 * Cloudflare Worker hosting Lupine Desktop 1.1.0 (Rust -> WebAssembly via nsh-platform-web + lupi.live WebGL2 3D stage)
 * and brokering least-privilege durable run inspection & GPU run submission to the
 * Lupine Durable Session Control Plane (`UPSTREAM_CONTROL_URL`) using server-held
 * tenant credentials (`DURABLE_TENANT_BEARER_TOKEN`), plus caller-authenticated
 * `/research/durable-runs*` pass-through so remote GPU simulators need only one URL.
 */

const ALLOWED_SUBPATHS = [
  /^$/,
  /^\/[A-Za-z0-9._:-]+$/,
  /^\/[A-Za-z0-9._:-]+\/export$/,
];

function jsonResponse(payload, status = 200) {
  return new Response(JSON.stringify(payload), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      "X-Content-Type-Options": "nosniff",
    },
  });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);

    if (url.pathname === "/health" && request.method === "GET") {
      return jsonResponse({
        ok: true,
        service: "lupine-desktop",
        version: "1.1.0",
        runtime: "nsh-platform-web-wasm32",
        molecule_stage: "lupi-webgl2-raycast-impostor-v1",
        cloud_bridge_configured: Boolean(
          (env.CONTROL_PLANE || env.UPSTREAM_CONTROL_URL) &&
            env.DURABLE_TENANT_BEARER_TOKEN,
        ),
        transport: env.CONTROL_PLANE ? "service-binding" : "https-upstream",
      });
    }

    if (
      url.pathname === "/research/durable-runs" ||
      url.pathname.startsWith("/research/durable-runs/")
    ) {
      if (request.method === "OPTIONS") {
        return new Response(null, {
          status: 204,
          headers: {
            "Access-Control-Allow-Methods": "GET, POST, PUT, OPTIONS",
            "Access-Control-Allow-Headers": "Authorization, Content-Type",
            "Cache-Control": "no-store",
          },
        });
      }
      const callerAuth = String(request.headers.get("Authorization") ?? "").trim();
      if (!callerAuth.startsWith("Bearer ") || callerAuth.length < 24) {
        return jsonResponse(
          {
            error: "Explicit caller Bearer token is required on /research/durable-runs.",
            reason_code: "missing_bearer_token",
          },
          401,
        );
      }
      const hasServiceBinding = Boolean(
        env.CONTROL_PLANE && typeof env.CONTROL_PLANE.fetch === "function",
      );
      const upstreamBase = hasServiceBinding
        ? "https://durable-control.internal"
        : String(env.UPSTREAM_CONTROL_URL ?? "")
            .trim()
            .replace(/\/+$/, "");
      if (!upstreamBase) {
        return jsonResponse(
          {
            error: "Upstream durable control plane is not configured.",
            reason_code: "bridge_unconfigured",
          },
          503,
        );
      }
      const targetUrl = `${upstreamBase}${url.pathname}${url.search}`;
      const bodyBytes =
        request.method === "GET" || request.method === "HEAD"
          ? undefined
          : await request.arrayBuffer();
      const upstreamInit = {
        method: request.method,
        headers: {
          Authorization: callerAuth,
          "Content-Type":
            request.headers.get("Content-Type") || "application/json; charset=utf-8",
          Accept: "application/json",
        },
        body: bodyBytes,
      };
      const upstreamResp = hasServiceBinding
        ? await env.CONTROL_PLANE.fetch(new Request(targetUrl, upstreamInit))
        : await fetch(targetUrl, upstreamInit);
      const respHeaders = new Headers();
      respHeaders.set(
        "Content-Type",
        upstreamResp.headers.get("Content-Type") || "application/json; charset=utf-8",
      );
      respHeaders.set("Cache-Control", "no-store");
      respHeaders.set("X-Content-Type-Options", "nosniff");
      return new Response(upstreamResp.body, {
        status: upstreamResp.status,
        headers: respHeaders,
      });
    }

    if (
      url.pathname === "/api/cloud-durable" ||
      url.pathname.startsWith("/api/cloud-durable/")
    ) {
      if (request.method === "OPTIONS") {
        return new Response(null, {
          status: 204,
          headers: {
            "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
            "Access-Control-Allow-Headers": "Content-Type",
            "Cache-Control": "no-store",
          },
        });
      }

      const hasServiceBinding = Boolean(
        env.CONTROL_PLANE && typeof env.CONTROL_PLANE.fetch === "function",
      );
      const upstreamBase = hasServiceBinding
        ? "https://durable-control.internal"
        : String(env.UPSTREAM_CONTROL_URL ?? "")
            .trim()
            .replace(/\/+$/, "");
      const tenantToken = String(env.DURABLE_TENANT_BEARER_TOKEN ?? "").trim();
      if (!upstreamBase || !tenantToken) {
        return jsonResponse(
          {
            error: "Cloud durable control bridge is not configured on this Worker.",
            reason_code: "bridge_unconfigured",
          },
          503,
        );
      }

      const subpath = url.pathname.slice("/api/cloud-durable".length);
      if (!ALLOWED_SUBPATHS.some((re) => re.test(subpath))) {
        return jsonResponse(
          {
            error: "Route not permitted by Cloud Desktop least-privilege proxy.",
            reason_code: "route_not_allowed",
          },
          403,
        );
      }

      if (
        !(
          (request.method === "GET" && subpath !== "") ||
          (request.method === "GET" && subpath === "") ||
          (request.method === "POST" && subpath === "")
        )
      ) {
        return jsonResponse(
          {
            error: "Only run listing, inspection, export, and new GPU run submission are permitted.",
            reason_code: "method_not_allowed",
          },
          405,
        );
      }

      const targetUrl = `${upstreamBase}/research/durable-runs${subpath}${url.search}`;
      const bodyBytes =
        request.method === "POST" ? await request.arrayBuffer() : undefined;

      const upstreamInit = {
        method: request.method,
        headers: {
          Authorization: `Bearer ${tenantToken}`,
          "Content-Type": "application/json; charset=utf-8",
          Accept: "application/json",
        },
        body: bodyBytes,
      };
      const upstreamResp = hasServiceBinding
        ? await env.CONTROL_PLANE.fetch(new Request(targetUrl, upstreamInit))
        : await fetch(targetUrl, upstreamInit);

      const respHeaders = new Headers();
      respHeaders.set(
        "Content-Type",
        upstreamResp.headers.get("Content-Type") || "application/json; charset=utf-8",
      );
      respHeaders.set("Cache-Control", "no-store");
      respHeaders.set("X-Content-Type-Options", "nosniff");
      return new Response(upstreamResp.body, {
        status: upstreamResp.status,
        headers: respHeaders,
      });
    }

    if (env.ASSETS) {
      const assetResp = await env.ASSETS.fetch(request);
      const headers = new Headers(assetResp.headers);
      headers.set("X-Content-Type-Options", "nosniff");
      headers.set("Referrer-Policy", "no-referrer");
      if (url.pathname.endsWith(".wasm")) {
        headers.set("Content-Type", "application/wasm");
      }
      return new Response(assetResp.body, {
        status: assetResp.status,
        headers,
      });
    }

    return jsonResponse({ error: "not_found" }, 404);
  },
};
