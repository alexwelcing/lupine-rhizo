import assert from "node:assert/strict";
import { test } from "node:test";
import { planAccess, selectAccess } from "../access-plan.mjs";

const source = "workspace.example";
const host = "pilot.example";
const admin = "owner@example.test";
const include = email => ({ email: { email } });
const policy = {
  id: "original", name: "Private console", decision: "allow", precedence: 5,
  include: [include(admin)], require: [{ auth_method: { auth_method: "mfa" } }],
  exclude: [{ country: { country_code: "AA" } }], session_duration: "30m",
  mfa_config: { session_duration: "15m" }, purpose_justification_required: true,
};
const baseline = {
  type: "self_hosted", domain: source + "/workspace/*", allowed_idps: ["provider"],
  auto_redirect_to_identity: true, session_duration: "24h", enable_binding_cookie: true,
  id: "source", aud: "old", mfa_config: { allowed_authenticators: ["totp"] },
};
const target = { name: "Rhizo Pi", type: "self_hosted", domain: host, id: "target", aud: "new" };
const plan = (apps, policies = [policy], extra = {}) => planAccess({ apps, source, host, policies, ...extra });
const reject = callback => assert.throws(callback, error =>
  error.message === "Access application or operator policy requires review");

test("only an explicit console baseline can supply a new operator", () => {
  for (const suffix of ["", "/workspace", "/workspace/*", "/workspace*", "/workspace/model-console"]) {
    const app = { ...baseline, domain: source + suffix };
    const apps = [{ ...baseline, domain: "other.example" }, { ...baseline, domain: source + "/admin" }, app];
    assert.deepEqual(selectAccess(apps, source, host), { app, existing: false });
  }
  const routed = { ...baseline, domain: source + "/admin",
    destinations: [{ type: "public", uri: source + "/workspace/*" }] };
  assert.equal(selectAccess([routed], source, host).app, routed);
  for (const apps of [[], [baseline, baseline], [{ ...baseline, domain: source + "/workspace/other" }],
    [{ ...baseline, domain: source + "/*" }], [{ ...baseline, type: "saas" }]]) reject(() => plan(apps));
  for (const bad of [source, "https://" + host, host + "/admin", "*.example", ""]) {
    reject(() => plan([baseline], [policy], { host: bad }));
  }
});

test("creates one hostname-only app and keeps identity factors, never service exceptions or source IDs", () => {
  const service = { decision: "non_identity", include: [{ service_token: { token_id: "other" } }] };
  const original = structuredClone({ baseline, policy });
  const { email, payload } = plan([baseline], [policy, service, { decision: "bypass" }]);
  assert.equal(email, admin);
  assert.equal(payload.type, "self_hosted");
  assert.equal(payload.name, target.name);
  assert.equal(payload.domain, host);
  assert.equal(payload.session_duration, "1h");
  assert.equal(payload.http_only_cookie_attribute, true);
  assert.deepEqual(payload.allowed_idps, baseline.allowed_idps);
  assert.deepEqual(payload.mfa_config, baseline.mfa_config);
  assert.equal(payload.auto_redirect_to_identity, true);
  assert.equal(payload.enable_binding_cookie, true);
  assert.equal(payload.id, undefined);
  assert.equal(payload.aud, undefined);
  assert.equal(payload.policies.length, 1);
  const [allow] = payload.policies;
  assert.deepEqual(allow, {
    name: "Rhizo Pi operator", decision: "allow", precedence: 1, include: [include(admin)],
    require: policy.require, exclude: policy.exclude, session_duration: "30m",
    mfa_config: policy.mfa_config, purpose_justification_required: true,
  });
  payload.allowed_idps.push("extra");
  allow.require.length = 0;
  assert.deepEqual({ baseline, policy }, original);
  assert.equal(plan([{ ...baseline, session_duration: "900s" }]).payload.session_duration, "900s");
});

test("explicit admin can narrow named source emails but cannot add an operator or erase a block", () => {
  const other = "second@example.test";
  const several = [{ ...policy, include: [include(admin), include(other)] }];
  reject(() => plan([baseline], several));
  const result = plan([baseline], several, { admin: admin.toUpperCase() });
  assert.deepEqual(result.payload.policies[0].include, [include(admin)]);
  reject(() => plan([baseline], [policy], { admin: other }));
  for (const policies of [
    [], [policy, policy], [policy, { decision: "deny" }], [{ decision: "non_identity" }],
    [{ ...policy, include: [{ everyone: {} }] }], [{ ...policy, include: [include("*@example.test")] }],
    [{ ...policy, include: [include(admin), { email_domain: { domain: "example.test" } }] }],
    [{ ...policy, include: [{ ...include(admin), everyone: {} }] }],
  ]) reject(() => plan([baseline], policies, { admin }));
});

test("a dedicated target is reused only for the exact operator policy", () => {
  const dedicated = { ...target, destinations: [{ type: "public", uri: host }], self_hosted_domains: [host] };
  assert.deepEqual(selectAccess([baseline, dedicated], source, host), { app: dedicated, existing: true });
  assert.deepEqual(plan([baseline, dedicated]), { email: admin, payload: null });
  reject(() => plan([target], [policy], { admin: "someone@example.test" }));
  for (const policies of [
    [policy, { decision: "non_identity" }], [policy, { decision: "bypass" }],
    [{ ...policy, include: [include(admin), include("second@example.test")] }],
  ]) reject(() => plan([target], policies, { admin }));
});

test("overlapping hostnames, wildcard destinations and public path overrides block activation", () => {
  const destination = { type: "public", uri: host };
  for (const apps of [
    [target, target], [{ ...target, name: "Another application" }], [{ ...target, type: "saas" }],
    [{ ...target, domain: "other.example" }], [{ ...target, allow_iframe: true }],
    [{ ...target, options_preflight_bypass: true }], [{ ...target, read_service_tokens_from_header: "Authorization" }],
    [{ ...target, self_hosted_domains: [host, source] }],
    [{ ...target, destinations: [{ ...destination, overrides: [{ behavior: "public", path_pattern: "/any" }] }] }],
    [{ ...baseline, destinations: [{ type: "all_workers" }] }],
  ]) reject(() => plan(apps));
  for (const domain of [host + "/api", host + "/*", "*.example", "*lot.example/chord", "p*.example",
    host + ":443", host + ".", host.toUpperCase()]) {
    reject(() => plan([baseline, { ...baseline, domain }]));
    reject(() => plan([target, { ...baseline, destinations: [{ ...destination, uri: domain }] }]));
  }
  assert.equal(plan([baseline, { ...baseline, domain: "*.other.example" }]).email, admin);
});
