// node --test infra/diag-worker/worker.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import worker from "./worker.js";

const REPORT = "LowMonitor tanılama · 2026-12-23\ndeck.log";

async function send({ body = REPORT, headers = {}, ok = true, github = 201, ...init } = {}) {
  const calls = [];
  globalThis.fetch = async (url, o) => (calls.push({ url, ...o }), new Response("{}", { status: github }));
  const req = new Request("https://x.dev" + (init.path ?? "/report"), {
    method: init.method ?? "POST",
    body: init.method === "GET" ? undefined : body,
    headers: { "content-length": String(Buffer.byteLength(body)), "user-agent": "LowMonitor/1.7.0", ...headers },
  });
  const env = { REPO: "o/r", GITHUB_TOKEN: "gizli", LIMITER: { limit: async () => ({ success: ok }) } };
  const res = await worker.fetch(req, env);
  return { status: res.status, text: await res.text(), calls };
}

test("rapor gizli depoda issue olur, yanıt bilgi sızdırmaz", async () => {
  const r = await send();
  assert.equal(r.status, 201);
  assert.equal(r.text, "");
  assert.equal(r.calls[0].url, "https://api.github.com/repos/o/r/issues");
  assert.equal(r.calls[0].headers.authorization, "Bearer gizli");
  const issue = JSON.parse(r.calls[0].body);
  assert.equal(issue.title, "Tanılama raporu: LowMonitor v1.7.0");
  assert.equal(issue.body, "```text\n" + REPORT + "\n```");
});

test("içerik kod çitinden çıkamaz", async () => {
  const r = await send({ body: REPORT + "\n````\n@biri" });
  assert.match(JSON.parse(r.calls[0].body).body, /^`{5}text\n[^]*\n`{5}$/);
});

test("geçersiz istekler GitHub'a ulaşmaz", async () => {
  for (const [o, status] of [
    [{ path: "/" }, 404],
    [{ method: "GET" }, 405],
    [{ ok: false }, 429],
    [{ body: REPORT + "x".repeat(60_000) }, 413],
    [{ headers: { "content-length": "" } }, 413],
    [{ body: "merhaba" }, 400],
  ]) {
    const r = await send(o);
    assert.equal(r.status, status, JSON.stringify(o).slice(0, 60));
    assert.equal(r.calls.length, 0);
  }
});

test("GitHub hatası 502 olur; sürüm başlığa yalnız x.y.z biçiminde girer", async () => {
  assert.equal((await send({ github: 401 })).status, 502);
  const r = await send({ headers: { "user-agent": "LowMonitor/@biri" } });
  assert.equal(JSON.parse(r.calls[0].body).title, "Tanılama raporu: LowMonitor v?");
});
