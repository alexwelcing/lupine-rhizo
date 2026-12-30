// Pure checks over a complete account inventory. No API data, emails or
// policy contents in errors. Callers must keep the result out of logs.
import { isDeepStrictEqual } from "node:util";

const name = "Rhizo Pi";
const consolePath = "/workspace/model-console";

function check(ok) {
  if (!ok) throw Error("Access application or operator policy requires review");
}

function hostname(value) {
  return typeof value === "string" && value.length <= 253 && value.includes(".") &&
    value.split(".").every(label => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(label));
}

// Access wildcards within a DNS label never span labels. A path wildcard
// can span slashes. Reject any overlap instead of relying on precedence.
function matches(pattern, text) {
  const parts = pattern.split("*");
  if (parts.length === 1) return pattern === text;
  if (!text.startsWith(parts[0]) || !text.endsWith(parts.at(-1))) return false;
  let pos = parts[0].length;
  for (const part of parts.slice(1, -1)) {
    const index = text.indexOf(part, pos);
    if (index === -1) return false;
    pos = index + part.length;
  }
  return pos <= text.length - parts.at(-1).length;
}

function covers(pattern, host) {
  const labels = host.split(".");
  const parts = pattern.split(".");
  return parts.length === labels.length && parts.every((part, i) => matches(part, labels[i]));
}

export function selectAccess(apps, source, host) {
  check(Array.isArray(apps) && hostname(source) && hostname(host) && source !== host);
  const targets = [], baseline = [];
  for (const app of apps) {
    const destinations = app?.destinations ?? [];
    const legacy = app?.self_hosted_domains ?? [];
    check(app && Array.isArray(destinations) && Array.isArray(legacy));
    // Worker-level Access breaks Roam's WebSocket upgrades.
    check(!destinations.some(d => d.type === "all_workers"));
    const domains = new Set([...legacy, ...destinations.filter(d => d.type === "public").map(d => d.uri)]);
    if (app.domain) domains.add(app.domain);
    let target = false, from = false;
    for (const domain of domains) {
      check(typeof domain === "string" && domain.length > 0 && !domain.includes("://"));
      const [pattern, ...path] = domain.split("/");
      const dns = pattern.toLowerCase().replace(/:\d+$/, "").replace(/\.$/, "");
      if (covers(dns, host)) {
        check(domain === host);
        target = true;
      }
      if (covers(dns, source)) {
        const suffix = path.length ? "/" + path.join("/") : "";
        if (consolePath.startsWith(suffix + "/") || matches(suffix, consolePath) || suffix === "/") {
          check(pattern === source && ["", "/workspace", "/workspace/*", "/workspace*", consolePath].includes(suffix));
          from = true;
        }
      }
    }
    if (target || from) {
      check(app.type === "self_hosted" && !destinations.some(d => d.overrides?.length));
    }
    if (target) {
      check(app.name === name && app.domain === host && domains.size === 1 &&
        destinations.every(d => d.type === "public") && !app.options_preflight_bypass &&
        !app.read_service_tokens_from_header && !app.allow_iframe);
      targets.push(app);
    } else {
      check(app.name !== name);
      if (from) baseline.push(app);
    }
  }
  check(targets.length === 1 || (!targets.length && baseline.length === 1));
  return { app: targets[0] ?? baseline[0], existing: targets.length === 1 };
}

function address(value) {
  check(typeof value === "string" && value.length <= 254);
  const [local, domain, extra] = value.trim().toLowerCase().split("@");
  check(extra === undefined && /^[a-z0-9._+-]+$/.test(local) && hostname(domain));
  return local + "@" + domain;
}

function seconds(value) {
  check(typeof value === "string" && /^(?:\d+[hms])+$/.test(value));
  const total = [...value.matchAll(/(\d+)([hms])/g)].reduce((sum, [, count, unit]) =>
    sum + Number(count) * ({ h: 3600, m: 60, s: 1 })[unit], 0);
  check(Number.isSafeInteger(total) && total > 0);
  return total;
}

function duration(value) {
  return value != null && seconds(value) < 3600 ? value : "1h";
}

function copy(source, keys) {
  return Object.fromEntries(keys.filter(key => source[key] != null).map(key => [key, structuredClone(source[key])]));
}

export function planAccess({ apps, policies, source, host, admin }) {
  const { app, existing } = selectAccess(apps, source, host);
  check(Array.isArray(policies) && policies.length > 0 && (!existing || policies.length === 1));
  const expected = admin ? address(admin) : undefined;
  const candidates = [];
  for (const policy of policies) {
    // Source service exceptions never travel with the human policy. A deny
    // rule could restrict this person, so do not silently drop it.
    if (!existing && ["non_identity", "bypass"].includes(policy?.decision)) continue;
    check(policy?.decision === "allow" && Array.isArray(policy.include) && policy.include.length > 0);
    check(!existing || policy.include.length === 1);
    for (const rule of policy.include) {
      check(rule?.email && Object.keys(rule).length === 1 && Object.keys(rule.email).length === 1);
      const email = address(rule.email.email);
      if (!expected || email === expected) candidates.push({ email, policy });
    }
  }
  check(candidates.length === 1);
  const [{ email, policy }] = candidates;
  check(!app.assertion_alg || app.assertion_alg === "RS256");
  if (existing) return { email, payload: null };
  check(app.allowed_idps == null || (Array.isArray(app.allowed_idps) &&
    app.allowed_idps.every(id => typeof id === "string" && id.length > 0)));
  for (const key of ["require", "exclude"]) check(policy[key] == null || Array.isArray(policy[key]));
  const allow = {
    name: "Rhizo Pi operator", decision: "allow", precedence: 1, include: [{ email: { email } }],
    ...copy(policy, ["require", "exclude", "mfa_config", "isolation_required",
      "purpose_justification_required", "purpose_justification_prompt", "approval_required",
      "approval_groups", "connection_rules", "policy_resolution_account_id"]),
  };
  if (policy.session_duration) allow.session_duration = duration(policy.session_duration);
  return { email, payload: {
    name, type: "self_hosted", domain: host, policies: [allow],
    session_duration: duration(app.session_duration), http_only_cookie_attribute: true,
    app_launcher_visible: false, allow_iframe: false, options_preflight_bypass: false,
    ...copy(app, ["allowed_idps", "auto_redirect_to_identity", "enable_binding_cookie",
      "same_site_cookie_attribute", "mfa_config"]),
  } };
}

// Compare readback to the independently derived policy, including after a
// partial creation or retry. A shorter session is safe. Missing factors are not.
export function verifyRestrictions(expected, app, policy) {
  const allow = expected.policies[0];
  check(app.http_only_cookie_attribute === true);
  check(seconds(app.session_duration) <= seconds(expected.session_duration));
  if (allow.session_duration || policy.session_duration) {
    check(seconds(policy.session_duration ?? app.session_duration) <=
      seconds(allow.session_duration ?? expected.session_duration));
  }
  for (const key of ["allowed_idps", "auto_redirect_to_identity", "enable_binding_cookie",
    "same_site_cookie_attribute", "mfa_config"]) {
    if (expected[key] != null) check(isDeepStrictEqual(expected[key], app[key]));
  }
  for (const key of ["require", "exclude", "approval_groups"]) {
    check(isDeepStrictEqual(allow[key] ?? [], policy[key] ?? []));
  }
  for (const key of ["approval_required", "isolation_required", "purpose_justification_required",
    "mfa_config", "purpose_justification_prompt", "connection_rules", "policy_resolution_account_id"]) {
    if (allow[key] != null) check(isDeepStrictEqual(allow[key], policy[key]));
  }
}
